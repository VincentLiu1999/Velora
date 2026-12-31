//go:build velora_forward

package main

import "C"

import (
	"context"
	"sync"
	"time"
	"unsafe"

	Cst "github.com/metacubex/mihomo/constant"
)

// A Rust worker owns the reservation until Release, including during DNS and
// listener startup. Cancel and core shutdown can signal it without taking the
// worker lock. Never hold the slot lock over a dial, wait or close.
type forwarding struct {
	id       int32
	ctx      context.Context
	cancel   context.CancelFunc
	released chan struct{}
	worker   sync.Mutex
	adapter  Cst.ProxyAdapter
	listener *forwardListener
	check    forwardCheck
}

var slot struct {
	sync.Mutex
	next    int32
	current *forwarding
}

func init() {
	session.beforeShutdown = func() {
		slot.Lock()
		f := slot.current
		slot.Unlock()
		if f != nil {
			f.cancel()
			<-f.released
		}
	}
}

//export VeloraForwardReserve
func VeloraForwardReserve() C.int {
	// The UI never waits for the core worker's initialization or shutdown.
	if !session.TryLock() {
		return 0
	}
	defer session.Unlock()
	if !session.active || !ready() {
		return 0
	}
	slot.Lock()
	defer slot.Unlock()
	if slot.current != nil || slot.next == 1<<31-1 {
		return 0
	}
	slot.next++
	ctx, cancel := context.WithCancel(context.Background())
	slot.current = &forwarding{id: slot.next, ctx: ctx, cancel: cancel, released: make(chan struct{})}
	return C.int(slot.next)
}

func reservation(id C.int) *forwarding {
	slot.Lock()
	defer slot.Unlock()
	if f := slot.current; f != nil && f.id == int32(id) {
		return f
	}
	return nil
}

//export VeloraForwardOpen
func VeloraForwardOpen(id C.int, ptr unsafe.Pointer, size C.int, port C.int) (result C.int) {
	defer func() {
		if recover() != nil {
			result = -3
		}
	}()
	f := reservation(id)
	if f == nil || ptr == nil || size < 1 || size > 64<<10 {
		return -1
	}
	f.worker.Lock()
	defer f.worker.Unlock()
	if f.ctx.Err() != nil || f.adapter != nil {
		return -3
	}
	if !validForwardPort(int(port)) {
		return -4
	}
	ctx, cancel := context.WithTimeout(f.ctx, 8*time.Second)
	defer cancel()
	data := C.GoBytes(ptr, size)
	defer clear(data)
	adapter, code := makeForwardNode(ctx, data)
	if code != 0 {
		return C.int(code)
	}
	f.adapter = adapter
	if ctx.Err() != nil {
		return -3
	}
	listener, err := listenForward(f.ctx, adapter, int(port))
	if err != nil {
		if port != 0 && f.ctx.Err() == nil {
			return -4
		}
		return -3
	}
	f.listener = listener
	return C.int(listener.port)
}

//export VeloraForwardWait
func VeloraForwardWait(id C.int) C.int {
	f := reservation(id)
	if f == nil {
		return -3
	}
	f.worker.Lock()
	listener := f.listener
	f.worker.Unlock()
	if listener == nil {
		return -3
	}
	<-listener.done
	if f.ctx.Err() == nil {
		return -3
	}
	return 0
}

//export VeloraForwardCancel
func VeloraForwardCancel(id C.int) {
	if f := reservation(id); f != nil {
		f.cancel()
	}
}

//export VeloraForwardRelease
func VeloraForwardRelease(id C.int) {
	f := reservation(id)
	if f == nil {
		return
	}
	f.cancel()
	f.worker.Lock()
	defer f.worker.Unlock()
	if reservation(id) != f {
		return
	}
	defer func() {
		_ = recover()
		slot.Lock()
		slot.current = nil
		close(f.released)
		slot.Unlock()
	}()
	if f.listener != nil {
		f.listener.stop()
	}
	if f.adapter != nil {
		_ = f.adapter.Close()
	}
}
