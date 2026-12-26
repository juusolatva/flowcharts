// Sample Go file exercising every construct the Go frontend supports.
// Used by integration tests; it is parsed, never compiled or executed.
package sample

import (
	"fmt"
	s "strings"
)

type Box[T any] struct {
	value T
}

func init() {
	setupA()
}

func init() {
	setupB()
}

func Map[T any, U any](items []T, fn func(T) U) []U {
	out := make([]U, 0)
	for _, item := range items {
		out = append(out, fn(item))
	}
	return out
}

func (b Box[T]) Get() T {
	return b.value
}

func (b *Box[T]) Process(x any) error {
	defer cleanup()
	if n := load(); n > 0 {
		go notify(n)
	} else if err := check(); err != nil {
		return err
	} else {
		logEmpty()
	}

	switch mode := choose(); mode {
	case 1, 2:
		stepA()
		fallthrough
	case 3:
		stepB()
	default:
		stepDefault()
	}
	return nil
}

func (b *Box[T]) Dispatch(x any) {
	switch {
	case ready():
		runReady()
	}

	switch v := x.(type) {
	case int:
		useInt(v)
	case string, []byte:
		fmt.Println(s.TrimSpace("ok"))
	default:
		panic("unsupported type")
	}
}

func (b *Box[T]) Poll(ch chan int) {
Outer:
	for i := 0; i < 10; i++ {
		select {
		case msg := <-ch:
			if msg == 0 {
				continue Outer
			}
			ch <- msg
		default:
			break Outer
		}
	}

	for ready() {
		tick()
	}
}

func (b *Box[T]) RunLoop() error {
Retry:
	work()
	if retryNeeded() {
		goto Retry
	}

	for {
		if done() {
			return nil
		}
	}
}
