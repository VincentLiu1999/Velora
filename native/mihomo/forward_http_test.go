//go:build velora_forward

package main

import (
	"bufio"
	"bytes"
	"context"
	"io"
	"net"
	"net/http"
	"strings"
	"testing"
	"time"
)

const syntheticHTTP = "GET http://site.invalid/a%2Fb?q=1 HTTP/1.1\r\nHost: site.invalid:80\r\n"

func openForwardHTTP(t *testing.T, f *forwardListener, mock *net.TCPListener, method string) (*net.TCPConn, *net.TCPConn) {
	t.Helper()
	request := strings.Replace(syntheticHTTP, "GET", method, 1) +
		"Content-Length: 0\r\n" +
		"Accept: text/plain\r\nConnection: keep-alive, Range\r\nRange: bytes=1-2\r\n" +
		"Proxy-Connection: Accept-Language\r\nAccept-Language: en\r\n" +
		"Proxy-Authorization: synthetic\r\nAuthorization: synthetic\r\nCookie: synthetic\r\nX-Local: synthetic\r\n\r\n"
	client, remote, got := exchangeForwardHTTP(t, f, mock, method, request)
	if got.Get("Accept") != "text/plain" {
		t.Fatal("missing allowed request field")
	}
	for field := range got {
		if field != "Accept" && field != "Connection" {
			t.Fatal("local header reached origin")
		}
	}
	return client, remote
}

func exchangeForwardHTTP(t *testing.T, f *forwardListener, mock *net.TCPListener, method, request string) (*net.TCPConn, *net.TCPConn, http.Header) {
	t.Helper()
	client := testForwardClient(t, f, request)
	_ = mock.SetDeadline(time.Now().Add(5 * time.Second))
	remote, err := mock.AcceptTCP()
	if err != nil {
		t.Fatal("no connection to mock proxy")
	}
	t.Cleanup(func() { _ = remote.Close() })
	_ = remote.SetDeadline(time.Now().Add(5 * time.Second))
	r := bufio.NewReader(remote)
	connect, err := http.ReadRequest(r)
	if err != nil || connect.Method != "CONNECT" || connect.RequestURI != "site.invalid:80" || connect.Header.Get("Proxy-Authorization") != "" {
		t.Fatal("unexpected adapter handshake for ordinary HTTP")
	}
	_, _ = io.WriteString(remote, "HTTP/1.1 200 OK\r\n\r\n")
	got, err := http.ReadRequest(r)
	if err != nil || got.Method != method || got.Host != "site.invalid" || got.RequestURI != "/a%2Fb?q=1" || !got.Close {
		t.Fatal("unexpected origin request")
	}
	if got.ContentLength != 0 || len(got.TransferEncoding) != 0 || got.Body != http.NoBody {
		t.Fatal("unexpected request body or framing")
	}
	return client, remote, got.Header
}

func TestForwardHTTPRevalidation(t *testing.T) {
	f, mock := testForwardProxy(t, t.Context())
	const date = "Sun, 06 Nov 1994 08:49:37 GMT"
	const modified = "If-Modified-Since: " + date + "\r\n"
	for _, method := range []string{"GET", "HEAD"} {
		for _, framing := range []string{"", "Content-Length: 123\r\n", "Transfer-Encoding: chunked\r\n"} {
			request := strings.Replace(syntheticHTTP, "GET", method, 1) + modified + "\r\n"
			client, remote, got := exchangeForwardHTTP(t, f, mock, method, request)
			if got.Get("If-Modified-Since") != date || len(got.Values("If-Modified-Since")) != 1 {
				t.Fatal("canonical modification date was not forwarded once")
			}
			// Length describes the selected representation, never a 304 body.
			_, _ = io.WriteString(remote, "HTTP/1.1 304 Not Modified\r\n"+framing+"Last-Modified: "+date+"\r\n\r\n5\r\nextra\r\n0\r\n\r\n")
			wire, err := io.ReadAll(client)
			header, body, ok := strings.Cut(string(wire), "\r\n\r\n")
			if err != nil || !ok || body != "" || !strings.HasPrefix(header, "HTTP/1.1 304 Not Modified\r\n") ||
				!strings.Contains(header, "Last-Modified: "+date) || strings.Contains(header, "Transfer-Encoding:") ||
				strings.Contains(header, "Content-Length: 123") != strings.HasPrefix(framing, "Content-Length:") {
				t.Fatal("unexpected 304 headers or payload")
			}
		}
	}
	const part = "Range: bytes=1-2\r\n"
	const guard = "If-Range: " + date + "\r\n"
	for i, tc := range []struct {
		method, fields   string
		partial, guarded bool
	}{
		{"GET", part + guard, true, true},
		{"GET", part, true, false},
		{"HEAD", part + guard, false, false},
		{"GET", guard, false, false},
		{"GET", part + part + guard, false, false},
		{"GET", part + guard + guard, false, false},
		{"GET", part + "If-Range: \"opaque\"\r\n", false, false},
		{"GET", part + guard + "Connection: Range\r\n", false, false},
		{"GET", part + guard + "Proxy-Connection: if-range\r\n", false, false},
		{"GET", modified + "If-None-Match: W/\"opaque\"\r\n", false, false},
		{"GET", modified + "If-None-Match: *\r\nConnection: If-None-Match\r\n", false, false},
		{"GET", modified + "Connection: if-modified-since\r\n", false, false},
		{"GET", modified + modified, false, false},
		{"GET", "If-Modified-Since: Sunday, 06-Nov-94 08:49:37 GMT\r\n", false, false},
		{"GET", "If-Modified-Since: Mon, 06 Nov 1994 08:49:37 GMT\r\n", false, false},
		{"GET", "If-Modified-Since: Sun, 06 Nov 1994 08:49:37.1 GMT\r\n", false, false},
	} {
		request := strings.Replace(syntheticHTTP, "GET", tc.method, 1) + tc.fields + "\r\n"
		client, remote, got := exchangeForwardHTTP(t, f, mock, tc.method, request)
		got.Del("Connection")
		if tc.partial {
			if got.Get("Range") != "bytes=1-2" || len(got.Values("Range")) != 1 {
				t.Fatal("missing or repeated requested range")
			}
			got.Del("Range")
		}
		if tc.guarded {
			if got.Get("If-Range") != date || len(got.Values("If-Range")) != 1 {
				t.Fatal("missing or repeated range validator")
			}
			got.Del("If-Range")
		}
		if len(got) != 0 {
			t.Fatalf("case %d: unexpected validator or unguarded range", i)
		}
		if tc.partial {
			_, _ = io.WriteString(remote, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 1-2/3\r\nContent-Length: 2\r\n\r\nbc")
			wire, err := io.ReadAll(client)
			if err != nil || !bytes.Contains(wire, []byte("Content-Range: bytes 1-2/3\r\n")) || !bytes.HasSuffix(wire, []byte("\r\n\r\nbc")) {
				t.Fatal("partial response lost its range or payload")
			}
		} else {
			_ = remote.Close()
			_ = client.Close()
		}
	}
}

func TestForwardHTTPEmbeddedAdapter(t *testing.T) {
	f, mock := testForwardProxy(t, t.Context())
	for _, tc := range []struct {
		method, response, want string
		status                 int
	}{
		{"GET", "302 Found\r\nLocation: http://other.invalid/\r\nContent-Length: 5\r\n\r\nhello", "hello", 302},
		{"GET", "200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2;ignored\r\nhe\r\n3\r\nllo\r\n0\r\n\r\n", "hello", 200},
		{"HEAD", "200 OK\r\nContent-Length: 5\r\n\r\n", "", 200},
	} {
		client, remote := openForwardHTTP(t, f, mock, tc.method)
		reply := strings.Replace(tc.response, "\r\n", "\r\nConnection: X-Private\r\nX-Private: secret\r\nSet-Cookie: secret\r\nProxy-Authenticate: secret\r\n", 1)
		_, _ = io.WriteString(remote, "HTTP/1.1 "+reply+"HTTP/1.1 200 OK\r\n\r\nsecret")
		wire, err := io.ReadAll(client)
		if err != nil || bytes.Contains(wire, []byte("secret")) || bytes.Contains(wire, []byte("ignored")) || bytes.Count(wire, []byte("HTTP/")) != 1 {
			t.Fatal("response fields or pipelined data leaked")
		}
		res, err := http.ReadResponse(bufio.NewReader(bytes.NewReader(wire)), &http.Request{Method: tc.method})
		if err != nil || !res.Close || res.StatusCode != tc.status || (tc.status == 302 && res.Header.Get("Location") != "http://other.invalid/") {
			t.Fatal("unexpected status, redirect or connection policy")
		}
		body, err := io.ReadAll(res.Body)
		_ = res.Body.Close()
		if err != nil || string(body) != tc.want {
			t.Fatal("unexpected response body")
		}
	}
	client, remote := openForwardHTTP(t, f, mock, "GET")
	_, _ = io.WriteString(remote, "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\nsecret")
	if data, err := io.ReadAll(client); err != nil || string(data) != "HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n" {
		t.Fatal("ambiguous framing was not reduced to a generic error")
	}
}

func TestForwardHTTPRejectBeforeDial(t *testing.T) {
	a := &rejectForwardDials{}
	f, err := listenForward(t.Context(), a, 0)
	if err != nil {
		t.Fatal("could not start fixture")
	}
	defer f.stop()
	for _, raw := range []string{
		strings.Replace(syntheticHTTP, "GET", "POST", 1),
		strings.Replace(syntheticHTTP, "http:", "https:", 1),
		strings.Replace(syntheticHTTP, "http://site.invalid", "", 1),
		strings.Replace(syntheticHTTP, "site.invalid", "other.invalid", 1),
		strings.Replace(syntheticHTTP, "site.invalid", "user@site.invalid", 1),
		strings.Replace(syntheticHTTP, "site.invalid", "site.invalid:443", 1),
		strings.Replace(syntheticHTTP, "/a%2F", "//a%2F", 1),
		strings.Replace(syntheticHTTP, "q=1", "q=1#fragment", 1),
		strings.ReplaceAll(syntheticHTTP, "site.invalid", "127.0.0.1"),
		strings.ReplaceAll(syntheticHTTP, "site.invalid", "[::1]"),
		strings.ReplaceAll(syntheticHTTP, "site.invalid", "test.local"),
		syntheticHTTP + "Host: site.invalid\r\n",
		syntheticHTTP + "Content-Length: 1\r\n",
		syntheticHTTP + "Content-Length: \r\n",
		syntheticHTTP + "Content-Length: 00\r\n",
		syntheticHTTP + "Content-Length: +0\r\n",
		syntheticHTTP + "Content-Length: 0, 0\r\n",
		syntheticHTTP + "Content-Length: 0\r\ncontent-length: 0\r\n",
		syntheticHTTP + "Content-Length: 0\r\nTransfer-Encoding: chunked\r\n",
		syntheticHTTP + "Content-Length: 0\r\nConnection: Content-Length\r\n",
		syntheticHTTP + "Content-Length: 0\r\nExpect: 100-continue\r\n",
		syntheticHTTP + "Transfer-Encoding: chunked\r\n",
		syntheticHTTP + "Connection: Content-Length\r\nContent-Length: 1\r\n",
		syntheticHTTP + "Upgrade: websocket\r\n",
		syntheticHTTP + "X: x\r\n folded\r\n",
	} {
		client := testForwardClient(t, f, raw+"\r\n")
		if data, err := io.ReadAll(client); err != nil || !strings.HasPrefix(string(data), "HTTP/1.1 400 ") {
			t.Fatal("unsafe ordinary request not refused")
		}
		_ = client.Close()
	}
	if a.count.Load() != 0 {
		t.Fatal("invalid request caused a dial")
	}
	for _, framing := range []string{"", "Content-Length: 0\r\n"} {
		input := syntheticHTTP + framing + "\r\n" + syntheticHTTP + "\r\n"
		r := bufio.NewReader(strings.NewReader(input))
		request, dest := readForwardHTTP(r)
		var out bytes.Buffer
		if dest == nil || request.Write(&out) != nil || strings.Count(out.String(), "GET ") != 1 || strings.Contains(out.String(), "Content-Length") {
			t.Fatal("pipelined request or framing was not isolated")
		}
		if extra, err := io.ReadAll(r); err != nil || string(extra) != syntheticHTTP+"\r\n" {
			t.Fatal("bodyless request consumed additional bytes")
		}
	}
}

func TestForwardHTTPEarlyHints(t *testing.T) {
	f, mock := testForwardProxy(t, t.Context())
	const hint = "HTTP/1.1 103 Early Hints\r\nLink: </asset>; rel=preload\r\nX-Hint: private\r\n\r\n"
	const final = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n"
	for _, method := range []string{"GET", "HEAD"} {
		client, remote := openForwardHTTP(t, f, mock, method)
		_, _ = io.WriteString(remote, strings.Repeat(hint, 4)+final+"hello")
		data, err := io.ReadAll(client)
		if err != nil || !bytes.HasPrefix(data, []byte("HTTP/1.1 200 OK\r\n")) || bytes.Contains(data, []byte("X-Hint")) || bytes.Contains(data, []byte("Link:")) {
			t.Fatal("early hints were forwarded or replaced the final response")
		}
		_, body, found := bytes.Cut(data, []byte("\r\n\r\n"))
		if !found || (method == "GET" && string(body) != "hello") || (method == "HEAD" && len(body) != 0) {
			t.Fatal("unexpected final body after early hints")
		}
	}
	// The last CRLF of the final response must fit in the same 16 KiB.
	const prefix = "HTTP/1.1 103 Early Hints\r\nX-Pad: "
	pad := strings.Repeat("a", forwardHeaderLimit-len(prefix)-len("\r\n\r\n")-len(final))
	exact := prefix + pad + "\r\n\r\n" + final
	if readForwardResponse(bufio.NewReaderSize(strings.NewReader(exact), forwardHeaderLimit), "HEAD") == nil {
		t.Fatal("response within the shared budget was refused")
	}
	for _, invalid := range []string{
		strings.Repeat(hint, 5), prefix + pad + "a\r\n\r\n",
		"HTTP/1.0 103 Early Hints\r\n\r\n",
		"HTTP/1.1 103 Early Hints\r\nContent-Length: 0\r\n\r\n",
		"HTTP/1.1 103 Early Hints\r\nTransfer-Encoding: chunked\r\n\r\n",
		"HTTP/1.1 103 Early Hints\r\nUpgrade: websocket\r\n\r\n",
		"HTTP/1.1 103 Early Hints\r\nConnection: Upgrade\r\n\r\n",
		hint + "HTTP/1.1 100 Continue\r\n\r\n",
		hint + "HTTP/1.1 101 Switching Protocols\r\n\r\n",
	} {
		client, remote := openForwardHTTP(t, f, mock, "GET")
		_, _ = io.WriteString(remote, invalid+final+"hello")
		if data, err := io.ReadAll(client); err != nil || string(data) != "HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n" {
			t.Fatal("invalid early hints did not produce a generic error")
		}
	}
	if readForwardResponse(bufio.NewReader(strings.NewReader(hint)), "HEAD") != nil {
		t.Fatal("early hints without a final response were accepted")
	}
}

func TestForwardHTTPResponseBoundaries(t *testing.T) {
	for _, value := range []string{
		"101 Switching Protocols\r\n", "407 Proxy Authentication Required\r\n",
		"200 OK\r\nContent-Length: -1\r\n", "200 OK\r\nContent-Length: 1\r\nContent-Length: 1\r\n",
		"200 OK\r\nTransfer-Encoding: gzip\r\n", "204 No Content\r\nContent-Length: 9\r\n",
		"204 No Content\r\nContent-Length: 0\r\n",
		"304 Not Modified\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n",
		"200 OK\r\nX: " + strings.Repeat("a", forwardHeaderLimit) + "\r\n",
	} {
		r := bufio.NewReaderSize(strings.NewReader("HTTP/1.1 "+value+"\r\n"), forwardHeaderLimit)
		if readForwardResponse(r, "GET") != nil {
			t.Fatal("invalid or oversized response accepted")
		}
	}
	for _, data := range []string{"\r\nhello", "Transfer-Encoding: chunked\r\n\r\n7\r\nhello", "Content-Length: 7\r\n\r\nhello"} {
		r := bufio.NewReader(strings.NewReader("HTTP/1.1 200 OK\r\n" + data))
		res := readForwardResponse(r, "GET")
		if res == nil {
			t.Fatal("valid response headers refused")
		}
		var out bytes.Buffer
		res.write(&out, r)
		got, err := http.ReadResponse(bufio.NewReader(&out), nil)
		if err != nil {
			t.Fatal("invalid downstream response")
		}
		body, err := io.ReadAll(got.Body)
		_ = got.Body.Close()
		if string(body) != "hello" || (err == nil) != strings.HasPrefix(data, "\r\n") {
			t.Fatal("truncated response looked complete or EOF-delimited response was lost")
		}
	}
}

func TestForwardHTTPCancelDuringBody(t *testing.T) {
	ctx, cancel := context.WithCancel(t.Context())
	defer cancel()
	f, mock := testForwardProxy(t, ctx)
	client, remote := openForwardHTTP(t, f, mock, "GET")
	_, _ = io.WriteString(remote, "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nhello")
	response, err := http.ReadResponse(bufio.NewReader(client), nil)
	if err != nil || response.StatusCode != 200 {
		t.Fatal("response never started")
	}
	cancel()
	select {
	case <-f.done:
	case <-time.After(3 * time.Second):
		t.Fatal("HTTP worker survived cancellation")
	}
	if _, err := io.ReadAll(response.Body); err == nil {
		t.Fatal("canceled transfer appeared complete")
	}
	_ = response.Body.Close()
}
