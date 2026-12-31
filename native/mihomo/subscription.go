package main

import "C"

import (
	"bytes"
	"compress/gzip"
	"context"
	"crypto/tls"
	"errors"
	"io"
	"net"
	"net/http"
	"net/netip"
	"net/url"
	"strconv"
	"strings"
	"time"
	"unsafe"

	Cst "github.com/metacubex/mihomo/constant"
)

const (
	subscriptionLink     = -4
	subscriptionNetwork  = -5
	subscriptionRefused  = -6
	subscriptionRedirect = -7
	maxLinkBytes         = 8192
)

var blockedDestination = errors.New("subscription destination not permitted")

func publicIP(ip netip.Addr) bool {
	ip = ip.Unmap()
	if ip.Zone() != "" || !ip.IsGlobalUnicast() || ip.IsPrivate() {
		return false
	}
	// IsGlobalUnicast includes shared, special-use and translation ranges.
	for _, prefix := range []string{
		"0.0.0.0/8", "100.64.0.0/10", "192.0.0.0/24", "192.0.2.0/24", "192.88.99.0/24",
		"198.18.0.0/15", "198.51.100.0/24", "203.0.113.0/24", "240.0.0.0/4",
		"::/96", "64:ff9b::/96", "64:ff9b:1::/48", "100::/64", "2001::/32", "2001:db8::/32", "2002::/16", "fec0::/10",
	} {
		if netip.MustParsePrefix(prefix).Contains(ip) {
			return false
		}
	}
	return true
}

func validLinkText(raw string) bool {
	if len(raw) == 0 || len(raw) > maxLinkBytes || strings.ContainsAny(raw, "#\\") {
		return false
	}
	for i := range len(raw) {
		if raw[i] < '!' || raw[i] > '~' {
			return false
		}
	}
	return true
}

func subscriptionURL(raw string) *url.URL {
	if !validLinkText(raw) {
		return nil
	}
	u, err := url.Parse(raw)
	if err != nil || u.Scheme != "https" || u.User != nil || u.Hostname() == "" || strings.HasSuffix(u.Host, ":") {
		return nil
	}
	if port := u.Port(); port != "" {
		if n, err := strconv.ParseUint(port, 10, 16); err != nil || n == 0 {
			return nil
		}
	}
	host := u.Hostname()
	if ip, err := netip.ParseAddr(host); err == nil {
		if !publicIP(ip) || ip.Is6() != strings.HasPrefix(u.Host, "[") {
			return nil
		}
	} else {
		if len(host) > 253 || !strings.Contains(host, ".") || strings.ContainsAny(u.Host, "[]") {
			return nil
		}
		for label := range strings.SplitSeq(host, ".") {
			if len(label) == 0 || len(label) > 63 || label[0] == '-' || label[len(label)-1] == '-' {
				return nil
			}
			for _, c := range label {
				if !(c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' || c == '-') {
					return nil
				}
			}
		}
	}
	return u
}

// Resolve and connect in the same dial function. Never hand a previously
// checked name back to the dialer for a second, potentially different lookup.
func subscriptionDial(ctx context.Context, network, address string) (net.Conn, error) {
	ctx, cancel := context.WithTimeout(ctx, 10*time.Second)
	defer cancel()
	host, port, err := net.SplitHostPort(address)
	if err != nil {
		return nil, blockedDestination
	}
	var resolver net.Resolver
	ips, err := resolver.LookupNetIP(ctx, "ip", host)
	if err != nil {
		return nil, err
	}
	for _, ip := range ips {
		if !publicIP(ip) {
			return nil, blockedDestination
		}
	}
	dialer := net.Dialer{Timeout: 4 * time.Second}
	for _, ip := range ips {
		conn, err := dialer.DialContext(ctx, network, net.JoinHostPort(ip.String(), port))
		if err == nil {
			return conn, nil
		}
	}
	return nil, errors.New("subscription connection failed")
}

func subscriptionTransport() *http.Transport {
	return &http.Transport{
		DialContext:            subscriptionDial,
		TLSClientConfig:        &tls.Config{MinVersion: tls.VersionTLS12},
		TLSHandshakeTimeout:    10 * time.Second,
		ResponseHeaderTimeout:  15 * time.Second,
		MaxResponseHeaderBytes: 32 << 10,
		DisableKeepAlives:      true,
		DisableCompression:     true,
	}
}

func subscriptionPort(u *url.URL) string {
	if u.Port() == "" {
		return "443"
	}
	return u.Port()
}

func subscriptionBody(r io.Reader) ([]byte, int) {
	body, err := io.ReadAll(io.LimitReader(r, maxProfileBytes+1))
	if len(body) > maxProfileBytes {
		return nil, profileLimit
	}
	if err != nil {
		return nil, subscriptionNetwork
	}
	return body, ok
}

func subscriptionResponse(response *http.Response) ([]byte, int) {
	defer response.Body.Close()
	if response.StatusCode != http.StatusOK || response.Header.Get("Content-Range") != "" {
		return nil, subscriptionRefused
	}
	if response.ContentLength > maxProfileBytes {
		return nil, profileLimit
	}
	media, _, _ := strings.Cut(response.Header.Get("Content-Type"), ";")
	switch strings.ToLower(strings.TrimSpace(media)) {
	case "text/html", "application/xhtml+xml":
		return nil, subscriptionRefused
	}
	body, status := subscriptionBody(response.Body)
	if status != ok {
		return nil, status
	}
	defer clear(body)
	if response.ContentLength >= 0 && int64(len(body)) != response.ContentLength {
		return nil, subscriptionNetwork
	}
	switch strings.ToLower(strings.Join(response.Header.Values("Content-Encoding"), ",")) {
	case "", "identity":
	case "gzip":
		r, err := gzip.NewReader(bytes.NewReader(body))
		if err != nil {
			return nil, subscriptionNetwork
		}
		defer r.Close()
		body, status = subscriptionBody(r)
		if status != ok {
			return nil, status
		}
		defer clear(body)
	default:
		return nil, subscriptionRefused
	}
	if bytes.HasPrefix(bytes.TrimSpace(bytes.TrimPrefix(body, []byte("\xef\xbb\xbf"))), []byte("<")) {
		return nil, subscriptionRefused
	}
	return profileJSON(body)
}

// RoundTrip deliberately skips client redirect, cookie and Referer handling.
// Every hop gets a fresh request and shares the original deadline.
func fetchSubscription(ctx context.Context, transport http.RoundTripper, raw string) ([]byte, int) {
	u := subscriptionURL(raw)
	if u == nil {
		return nil, subscriptionLink
	}
	for hops := 0; ; hops++ {
		req, err := http.NewRequestWithContext(ctx, http.MethodGet, u.String(), nil)
		if err != nil {
			return nil, subscriptionLink
		}
		req.Header.Set("User-Agent", "clash.meta/"+strings.TrimPrefix(Cst.Version, "v")+" (Velora)")
		req.Header.Set("Accept-Encoding", "gzip")
		req.Header.Set("Cache-Control", "no-store")
		response, err := transport.RoundTrip(req)
		if errors.Is(err, blockedDestination) {
			return nil, subscriptionLink
		}
		if err != nil {
			return nil, subscriptionNetwork
		}
		switch response.StatusCode {
		case 301, 302, 303, 307, 308:
			response.Body.Close()
			location := response.Header.Get("Location")
			if hops >= 3 || !validLinkText(location) || len(response.Header.Values("Location")) != 1 {
				return nil, subscriptionRedirect
			}
			target, err := u.Parse(location)
			if err != nil || subscriptionURL(target.String()) == nil || !strings.EqualFold(target.Hostname(), u.Hostname()) || subscriptionPort(target) != subscriptionPort(u) {
				return nil, subscriptionRedirect
			}
			u = target
		default:
			return subscriptionResponse(response)
		}
	}
}

// Only private node records or a numeric error may leave this function.
// Neither the original link nor transport errors are logged or retained.
//
//export VeloraSubscription
func VeloraSubscription(input unsafe.Pointer, length C.int, output unsafe.Pointer, capacity C.int) (result C.int) {
	defer func() {
		if recover() != nil {
			result = subscriptionNetwork
		}
	}()
	if input == nil || length <= 0 || length > maxLinkBytes || output == nil || capacity <= 0 {
		return subscriptionLink
	}
	ctx, cancel := context.WithTimeout(context.Background(), 25*time.Second)
	defer cancel()
	link := string(unsafe.Slice((*byte)(input), int(length)))
	data, status := fetchSubscription(ctx, subscriptionTransport(), link)
	if status != ok {
		return C.int(status)
	}
	defer clear(data)
	if len(data) > int(capacity) {
		return profileLimit
	}
	copy(unsafe.Slice((*byte)(output), len(data)), data)
	return C.int(len(data))
}
