package main

import (
	"bytes"
	"compress/gzip"
	"context"
	"crypto/x509"
	"errors"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"net/netip"
	"strings"
	"testing"
	"time"
	"unsafe"
)

type subscriptionFixture func(*http.Request) (*http.Response, error)

func (f subscriptionFixture) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }

func sampleResponse(code int, body string) *http.Response {
	return &http.Response{StatusCode: code, Body: io.NopCloser(strings.NewReader(body)), Header: make(http.Header), ContentLength: int64(len(body))}
}

const sampleLink = "https://example.invalid/catalog?sample=discarded"

// Each response fixture adds a top-level section outside the checked subset.
const partialCatalog = `{"nodes":` + sampleNodes + `,"issues":8}`

func TestSubscriptionDestinationPolicy(t *testing.T) {
	for _, link := range []string{
		sampleLink, "HTTPS://example.invalid:443/files%20here", "https://example.invalid:8443",
	} {
		if subscriptionURL(link) == nil {
			t.Fatal("valid synthetic link rejected")
		}
	}
	never := subscriptionFixture(func(*http.Request) (*http.Response, error) {
		t.Fatal("unexpected request")
		return nil, nil
	})
	for _, link := range []string{
		"", "http://example.invalid", "https:opaque", "https://", "https://example.invalid:0", "https://example.invalid:",
		"https://example.invalid:65536", "https://user@example.invalid", "https://@example.invalid", "https://localhost/",
		"https://example.invalid\\path", "https://example.invalid/#", sampleLink + "\n", sampleLink + " ", sampleLink + "☃",
		"https://127.0.0.1", "https://[::ffff:10.0.0.1]", "https://[::1]", sampleLink + strings.Repeat("x", maxLinkBytes),
	} {
		if data, code := fetchSubscription(t.Context(), never, link); data != nil || code != subscriptionLink {
			t.Fatal("invalid link did not fail closed")
		}
	}
	for _, ip := range []string{"0.0.0.0", "100.64.1.2", "127.1.2.3", "10.0.0.1", "172.16.0.1", "192.168.0.1", "169.254.1.2", "224.0.0.1", "::", "::1", "fc00::1", "fe80::1", "ff02::1", "::ffff:127.0.0.1", "64:ff9b::7f00:1"} {
		if publicIP(netip.MustParseAddr(ip)) {
			t.Fatal("non-public address accepted")
		}
	}
	if _, err := subscriptionDial(t.Context(), "tcp", "127.0.0.1:443"); !errors.Is(err, blockedDestination) {
		t.Fatal("actual dialer must reject private results before connecting")
	}
	tr := subscriptionTransport()
	if tr.Proxy != nil || tr.TLSClientConfig.InsecureSkipVerify || tr.MaxResponseHeaderBytes <= 0 || tr.DialContext == nil {
		t.Fatal("expected direct, bounded, verified transport")
	}
}

func gzipSample(t *testing.T, raw string) string {
	t.Helper()
	var buf bytes.Buffer
	w := gzip.NewWriter(&buf)
	if _, err := io.WriteString(w, raw); err != nil {
		t.Fatal(err)
	}
	if err := w.Close(); err != nil {
		t.Fatal(err)
	}
	return buf.String()
}

func TestSubscriptionVerifiedTLS(t *testing.T) {
	compressed := gzipSample(t, sampleProfile+"extra: discarded\n")
	server := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.TLS == nil || r.Method != http.MethodGet || r.Host != "example.com" || r.RequestURI != "/synthetic?format=yaml" ||
			r.Header.Get("Accept-Encoding") != "gzip" || !strings.HasPrefix(r.UserAgent(), "clash.meta/") || r.Referer() != "" {
			t.Error("unexpected loopback request")
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		w.Header().Set("Content-Type", "application/yaml")
		w.Header().Set("Content-Encoding", "gzip")
		w.Header().Set("sUbScRiPtIoN-UsErInFo", "Download=234; upload=123;total = 345; expire=1893456000; ignored=discarded")
		_, _ = io.WriteString(w, compressed)
	}))
	defer server.Close()
	loopback := server.Listener.Addr().(*net.TCPAddr)
	if !loopback.IP.IsLoopback() {
		t.Fatal("expected a loopback-only fixture")
	}
	// Trust only the fixture certificate. The request hostname still has to
	// match its SAN; no DNS lookup or external connection is performed.
	tr := subscriptionTransport()
	tr.TLSClientConfig.RootCAs = x509.NewCertPool()
	tr.TLSClientConfig.RootCAs.AddCert(server.Certificate())
	tr.DialContext = func(ctx context.Context, network, address string) (net.Conn, error) {
		if address != "example.com:443" {
			return nil, blockedDestination
		}
		return (&net.Dialer{}).DialContext(ctx, network, loopback.String())
	}
	defer tr.CloseIdleConnections()
	ctx, cancel := context.WithTimeout(t.Context(), 5*time.Second)
	defer cancel()
	data, status := fetchSubscription(ctx, tr, "https://example.com/synthetic?format=yaml")
	want := strings.TrimSuffix(partialCatalog, "}") + `,"usage":{"upload":123,"download":234,"total":345,"expire":1893456000}}`
	if status != ok || string(data) != want {
		t.Fatalf("verified TLS fixture failed with status %d", status)
	}
}

func TestSubscriptionUsage(t *testing.T) {
	for i, test := range []struct {
		lines []string
		want  string
	}{
		{nil, ""},
		{[]string{""}, ""},
		{[]string{"unknown=discarded; expire=0"}, ""},
		{[]string{"upload=0;download=0;total=0;expire=0"}, `{"upload":0,"download":0,"total":0}`},
		{[]string{" \tUpLoAd\t=\t001 \t; ; invalid ;"}, `{"upload":1}`},
		{[]string{"expire=253402300799"}, `{"expire":253402300799}`},
		{[]string{"total=42;expire=253402300800"}, `{"total":42}`},
		{[]string{"download=18446744073709551615; upload=18446744073709551616; expire=1893456000000"}, `{"download":18446744073709551615}`},
		{[]string{"upload=+1;download=1.2;total=-1;expire=0x50"}, ""},
		{[]string{"download=;upload=1=2;total=10MB;expire=1"}, `{"expire":1}`},
		{[]string{"download=4;DOWNLOAD=8;download=5;total=9"}, `{"total":9}`},
		{[]string{"total=invalid;total=7;upload=8;upload;expire=9;expire=9"}, ""},
		{[]string{"upload=3", "download=4"}, ""},
		{[]string{"upload=3, download=4;total=5"}, ""},
		{[]string{"upload=3;" + strings.Repeat("x", 1024)}, ""},
	} {
		r := sampleResponse(200, sampleProfile+"usage: {total: 777}\n")
		for _, line := range test.lines {
			r.Header.Add("subscription-userinfo", line)
		}
		want := partialCatalog
		if test.want != "" {
			want = strings.TrimSuffix(want, "}") + `,"usage":` + test.want + "}"
		}
		if data, status := subscriptionResponse(r); status != ok || string(data) != want {
			t.Fatalf("usage fixture %d returned unexpected projection or status %d", i, status)
		}
	}
	r := sampleResponse(200, sampleProfile+"proxy-providers: {extra: {type: file, path: nonexistent}}\n")
	r.Header.Set("Subscription-Userinfo", "expire=1893456000")
	want := `{"nodes":` + sampleNodes + `,"issues":8,"usage":{"expire":1893456000}}`
	if data, status := subscriptionResponse(r); status != ok || string(data) != want {
		t.Fatal("compatibility warnings should coexist with usage and omit provider details")
	}
}

func TestSubscriptionRedirectsAndProjection(t *testing.T) {
	calls := 0
	steps := []string{"catalog?sample=discarded", "first", "second", "last"}
	transport := subscriptionFixture(func(req *http.Request) (*http.Response, error) {
		if req.Method != "GET" || calls >= len(steps) || req.URL.RequestURI() != "/"+steps[calls] ||
			req.Referer() != "" || req.Header.Get("Cookie") != "" || req.Header.Get("Authorization") != "" ||
			!strings.HasPrefix(req.UserAgent(), "clash.meta/") || req.Header.Get("Accept-Encoding") != "gzip" {
			t.Fatal("unexpected request or leaked metadata")
		}
		calls++
		if calls < 4 {
			r := sampleResponse(302, "discarded")
			r.Header.Set("Location", []string{"first", "/second", "https://EXAMPLE.invalid:443/last"}[calls-1])
			r.Header.Set("Set-Cookie", "sample=discarded")
			r.Header.Set("Subscription-Userinfo", "total=123")
			return r, nil
		}
		r := sampleResponse(200, gzipSample(t, sampleProfile+"extra: discarded\n"))
		r.Header.Set("Content-Encoding", "gzip")
		return r, nil
	})
	data, status := fetchSubscription(t.Context(), transport, sampleLink)
	if calls != 4 || status != ok || string(data) != partialCatalog {
		t.Fatal("redirect metadata must not appear in the final projection")
	}
}

func TestSubscriptionUnsafeRedirects(t *testing.T) {
	for _, location := range []string{"", "#fragment", "http://example.invalid", "//other.invalid", "https://example.invalid:444", "https://user@example.invalid", "\\other.invalid", "/loop"} {
		calls := 0
		transport := subscriptionFixture(func(*http.Request) (*http.Response, error) {
			calls++
			response := sampleResponse(307, sampleProfile)
			response.Header.Set("Location", location)
			return response, nil
		})
		data, code := fetchSubscription(t.Context(), transport, sampleLink)
		if data != nil || code != subscriptionRedirect || (location == "/loop" && calls != 4) || (location != "/loop" && calls != 1) {
			t.Fatal("unsafe or excessive redirect followed")
		}
	}
}

func TestSubscriptionFailuresNeverReturnPayloads(t *testing.T) {
	large := strings.Repeat("x", maxProfileBytes+1)
	for _, test := range []struct {
		status              int
		body, header, value string
		want                int
	}{
		{403, sampleProfile, "", "", subscriptionRefused},
		{206, sampleProfile, "", "", subscriptionRefused},
		{200, sampleProfile, "Content-Range", "bytes 0-9/99", subscriptionRefused},
		{200, sampleProfile, "Content-Type", "text/html; charset=utf-8", subscriptionRefused},
		{200, " <html>discarded", "", "", subscriptionRefused},
		{200, sampleProfile, "Content-Encoding", "br", subscriptionRefused},
		{200, "proxies: [", "", "", profileInvalid},
		{200, "proxies: []", "", "", profileUnsupported},
		{200, large, "", "", profileLimit},
		{200, gzipSample(t, large), "Content-Encoding", "gzip", profileLimit},
		{200, "broken", "Content-Encoding", "gzip", subscriptionNetwork},
	} {
		r := sampleResponse(test.status, test.body)
		r.Header.Set("Subscription-Userinfo", "total=123")
		r.ContentLength = -1
		if test.header != "" {
			r.Header.Set(test.header, test.value)
		}
		if data, code := subscriptionResponse(r); data != nil || code != test.want {
			t.Fatalf("unexpected response code %d, expected %d", code, test.want)
		}
	}
	for err, want := range map[error]int{blockedDestination: subscriptionLink, context.DeadlineExceeded: subscriptionNetwork, errors.New(sampleLink): subscriptionNetwork} {
		transport := subscriptionFixture(func(*http.Request) (*http.Response, error) { return nil, err })
		if data, code := fetchSubscription(t.Context(), transport, sampleLink); data != nil || code != want {
			t.Fatal("error details must not be returned")
		}
	}
	bad := []byte("http://example.invalid")
	out := []byte("!")
	if VeloraSubscription(unsafe.Pointer(&bad[0]), 4, unsafe.Pointer(&out[0]), 1) != subscriptionLink || out[0] != '!' {
		t.Fatal("invalid ABI input must not write output")
	}
}
