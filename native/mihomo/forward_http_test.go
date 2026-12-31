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
		"Accept: text/plain\r\nConnection: keep-alive, Range\r\nRange: bytes=1-2\r\n" +
		"Proxy-Connection: Accept-Language\r\nAccept-Language: en\r\n" +
		"Proxy-Authorization: synthetic\r\nAuthorization: synthetic\r\nCookie: synthetic\r\nX-Local: synthetic\r\n\r\n"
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
	if err != nil || got.Method != method || got.Host != "site.invalid" || got.RequestURI != "/a%2Fb?q=1" || !got.Close || got.Header.Get("Accept") != "text/plain" {
		t.Fatal("unexpected origin request")
	}
	for field := range got.Header {
		if field != "Accept" && field != "Connection" {
			t.Fatal("local header reached origin")
		}
	}
	return client, remote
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
		syntheticHTTP + "Content-Length: 0\r\n",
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
	input := syntheticHTTP + "\r\n" + syntheticHTTP + "\r\n"
	request, dest := readForwardHTTP(bufio.NewReader(strings.NewReader(input)))
	var out bytes.Buffer
	if dest == nil || request.Write(&out) != nil || strings.Count(out.String(), "GET ") != 1 {
		t.Fatal("pipelined request was not isolated")
	}
}

func TestForwardHTTPResponseBoundaries(t *testing.T) {
	for _, value := range []string{
		"101 Switching Protocols\r\n", "407 Proxy Authentication Required\r\n",
		"200 OK\r\nContent-Length: -1\r\n", "200 OK\r\nContent-Length: 1\r\nContent-Length: 1\r\n",
		"200 OK\r\nTransfer-Encoding: gzip\r\n", "204 No Content\r\nContent-Length: 9\r\n",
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
