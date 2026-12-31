//go:build velora_forward

package main

import (
	"bufio"
	"bytes"
	"io"
	"net"
	"net/http"
	"net/http/httputil"
	"net/url"
	"strconv"
	"strings"
	"time"

	C "github.com/metacubex/mihomo/constant"
)

// One request per socket. Only the adapter may open the remote connection;
// there is no HTTP transport, redirect handler, DNS lookup or direct retry.
func forwardHTTP(client, upstream net.Conn, request *http.Request, deadline time.Time) {
	if upstream.SetDeadline(deadline) != nil || request.Write(upstream) != nil {
		forwardBadGateway(client)
		return
	}
	reader := bufio.NewReaderSize(upstream, forwardHeaderLimit)
	response := readForwardResponse(reader, request.Method)
	if response == nil {
		forwardBadGateway(client)
		return
	}
	// A finite body budget also bounds a stalled reader or an endless origin.
	end := time.Now().Add(2 * time.Minute)
	if upstream.SetDeadline(end) != nil || client.SetDeadline(end) != nil {
		forwardBadGateway(client)
		return
	}
	// Once response bytes have been committed, errors only close the socket.
	response.write(client, reader)
}

func forwardFieldName(name string) bool {
	// forwardLine has already ruled out controls other than horizontal tab.
	return name != "" && !strings.ContainsAny(name, "()<>@,;:\\\"/[]?={} \t")
}

func forwardFields(r *bufio.Reader, remaining *int) http.Header {
	h := make(http.Header)
	for {
		line, ok := forwardLine(r, remaining)
		if !ok {
			return nil
		}
		if line == "" {
			break
		}
		name, value, found := strings.Cut(line, ":")
		if !found || !forwardFieldName(name) {
			return nil
		}
		h.Add(name, strings.TrimSpace(value))
	}
	if h["Upgrade"] != nil || h["Expect"] != nil || h["Trailer"] != nil {
		return nil
	}
	// Dropping an entity tag (including a connection-nominated one) must
	// not activate a lower-priority date condition at the origin.
	if h["If-None-Match"] != nil {
		h.Del("If-Modified-Since")
	}
	// Process both sets of nominations before deleting either field. Never
	// let a connection option remove framing or change the destination.
	for _, value := range append(h.Values("Connection"), h.Values("Proxy-Connection")...) {
		for field := range strings.SplitSeq(value, ",") {
			name := http.CanonicalHeaderKey(strings.TrimSpace(field))
			if !forwardFieldName(name) || name == "Host" || name == "Content-Length" || name == "Transfer-Encoding" || name == "Upgrade" {
				return nil
			}
			// Removing a nominated condition must not turn a guarded resume
			// into an unconditional request for a different representation.
			if name == "If-Range" && h[name] != nil {
				h.Del("Range")
			}
			h.Del(name)
		}
	}
	for name := range h {
		switch name {
		case "Connection", "Keep-Alive", "Te", "Authorization", "Www-Authenticate", "Authentication-Info",
			"Cookie", "Cookie2", "Set-Cookie", "Set-Cookie2", "Alt-Svc":
			h.Del(name)
		default:
			if strings.HasPrefix(name, "Proxy-") {
				h.Del(name)
			}
		}
	}
	return h
}

// Accept only one canonical IMF-fixdate. Parsing alone permits mismatched
// weekdays and fractional seconds; never forward opaque entity tags.
func forwardDate(values []string) bool {
	if len(values) != 1 || len(values[0]) != len(http.TimeFormat) {
		return false
	}
	date, err := time.Parse(http.TimeFormat, values[0])
	return err == nil && date.Format(http.TimeFormat) == values[0]
}

func readForwardHTTP(r *bufio.Reader) (*http.Request, *C.Metadata) {
	remaining := forwardHeaderLimit
	line, ok := forwardLine(r, &remaining)
	method, rest, _ := strings.Cut(line, " ")
	raw, version, _ := strings.Cut(rest, " ")
	if !ok || (method != "GET" && method != "HEAD") || version != "HTTP/1.1" || strings.ContainsAny(raw, "#\\\t") {
		return nil, nil
	}
	u, err := url.ParseRequestURI(raw)
	if err != nil || u.Scheme != "http" || u.User != nil || u.Host == "" || strings.HasPrefix(u.EscapedPath(), "//") {
		return nil, nil
	}
	host := strings.TrimSuffix(u.Host, ":80")
	dest := forwardDestination(host+":80", 80)
	if dest == nil {
		return nil, nil
	}
	h := forwardFields(r, &remaining)
	if len(h.Values("Host")) != 1 || !strings.EqualFold(strings.TrimSuffix(h.Get("Host"), ":80"), host) || h["Transfer-Encoding"] != nil {
		return nil, nil
	}
	// Some clients explicitly declare an empty body. Never merge lengths or
	// carry the framing header into the rebuilt request.
	if lengths := h.Values("Content-Length"); lengths != nil && (len(lengths) != 1 || lengths[0] != "0") {
		return nil, nil
	}
	// Rebuild an origin-form request; never relay buffered client bytes or
	// arbitrary extension fields, including local authentication material.
	clean := make(http.Header)
	for _, name := range []string{"Accept", "Accept-Encoding", "Accept-Language"} {
		if values := h.Values(name); values != nil {
			clean[name] = values
		}
	}
	if dates := h.Values("If-Modified-Since"); forwardDate(dates) {
		clean["If-Modified-Since"] = dates
	}
	if ranges := h.Values("Range"); method == "GET" && len(ranges) == 1 && ranges[0] != "" {
		// Fall back to a full read if a supplied validator cannot be sent.
		if dates := h.Values("If-Range"); dates == nil {
			clean["Range"] = ranges
		} else if forwardDate(dates) {
			clean["Range"], clean["If-Range"] = ranges, dates
		}
	}
	clean.Set("User-Agent", "") // Suppress the default Go user agent.
	return &http.Request{Method: method, URL: u, Host: u.Host, Header: clean, Close: true}, dest
}

type forwardResponse struct {
	status  string
	fields  http.Header
	body    bool
	length  int64 // -1 for chunked or EOF-delimited messages
	chunked bool
}

func readForwardHead(r *bufio.Reader) (string, int, http.Header) {
	remaining := forwardHeaderLimit
	line, ok := forwardLine(r, &remaining)
	// Discard Early Hints; only the final response can reach the client. All
	// status lines and fields share the same byte budget and setup deadline.
	for hints := 0; line == "HTTP/1.1 103" || strings.HasPrefix(line, "HTTP/1.1 103 "); hints++ {
		if hints == 4 {
			return "", 0, nil
		}
		h := forwardFields(r, &remaining)
		if h == nil || h["Content-Length"] != nil || h["Transfer-Encoding"] != nil {
			return "", 0, nil
		}
		line, ok = forwardLine(r, &remaining)
	}
	version, rest, _ := strings.Cut(line, " ")
	status, _, _ := strings.Cut(rest, " ")
	code, err := strconv.Atoi(status)
	if !ok || (version != "HTTP/1.1" && version != "HTTP/1.0") || err != nil || len(status) != 3 || code < 200 || code > 599 || code == 407 {
		return "", 0, nil
	}
	return version, code, forwardFields(r, &remaining)
}

func readForwardResponse(r *bufio.Reader, method string) *forwardResponse {
	version, code, h := readForwardHead(r)
	if h == nil {
		return nil
	}
	lengths, encodings := h.Values("Content-Length"), h.Values("Transfer-Encoding")
	if len(lengths)+len(encodings) > 1 || (code == 204 && (lengths != nil || encodings != nil)) {
		return nil
	}
	res := &forwardResponse{status: strconv.Itoa(code) + " " + http.StatusText(code), fields: h, length: -1,
		body: method != "HEAD" && code != 204 && code != 205 && code != 304}
	if lengths != nil {
		n, err := strconv.ParseUint(lengths[0], 10, 63)
		if err != nil || (code == 205 && n != 0) {
			return nil
		}
		res.length = int64(n)
		h.Set("Content-Length", strconv.FormatUint(n, 10))
	}
	if encodings != nil {
		if version != "HTTP/1.1" || !strings.EqualFold(encodings[0], "chunked") || code == 205 {
			return nil
		}
		res.chunked = true
		h.Del("Transfer-Encoding")
	}
	if res.body && res.length < 0 {
		h.Set("Transfer-Encoding", "chunked")
	}
	h.Set("Connection", "close")
	return res
}

func (res *forwardResponse) write(client io.Writer, r *bufio.Reader) {
	var header bytes.Buffer
	header.WriteString("HTTP/1.1 " + res.status + "\r\n")
	if res.fields.Write(&header) != nil {
		return
	}
	header.WriteString("\r\n")
	if _, err := header.WriteTo(client); err != nil || !res.body {
		return
	}
	if res.length >= 0 {
		_, _ = io.CopyN(client, r, res.length)
		return
	}
	// Decode and regenerate chunks. Never pass through extensions, trailers,
	// subsequent messages or a successful terminator after a truncated body.
	var body io.Reader = r
	if res.chunked {
		body = httputil.NewChunkedReader(r)
	}
	w := httputil.NewChunkedWriter(client)
	if _, err := io.Copy(w, body); err != nil {
		return
	}
	if res.chunked {
		remaining := forwardHeaderLimit
		if line, ok := forwardLine(r, &remaining); !ok || line != "" {
			return
		}
	}
	if w.Close() == nil {
		_, _ = io.WriteString(client, "\r\n")
	}
}
