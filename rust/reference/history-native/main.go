// Native subprocess adapter: all lifecycle operations call production history.
package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"strconv"
	"time"

	"github.com/alexgorbatchev/cron-person-cli/internal/history"
)

func emit(output io.Writer, value any, err error) {
	if err != nil {
		value = map[string]any{"error": err.Error(), "error_b64": base64.StdEncoding.EncodeToString([]byte(err.Error())), "not_found": errors.Is(err, history.ErrNotFound)}
	}
	if err := json.NewEncoder(output).Encode(value); err != nil {
		panic(err)
	}
}

type shortWriter struct{ mode string }

func (w shortWriter) Write(p []byte) (int, error) {
	switch w.mode {
	case "zero":
		return 0, nil
	case "short":
		return len(p) / 2, nil
	case "error":
		return 0, errors.New("writer failed")
	default:
		panic("unknown writer")
	}
}
func main() {
	run(os.Args[1:], os.Stdin, os.Stdout)
}

func run(args []string, input io.Reader, output io.Writer) {
	emit := func(value any, err error) { emit(output, value, err) }
	if len(args) < 2 {
		panic("operation root required")
	}
	op, root := args[0], args[1]
	log := history.New(root)
	switch op {
	case "root64":
		data, err := base64.StdEncoding.DecodeString(root)
		if err != nil {
			panic(err)
		}
		runs, err := history.New(string(data)).List(history.Filter{})
		emit(runs, err)
	case "writer":
		run, err := log.Get(args[2])
		if err != nil {
			emit(nil, err)
			return
		}
		tail, err := strconv.Atoi(args[3])
		if err != nil {
			panic(err)
		}
		emit(true, log.WriteOutput(shortWriter{mode: args[4]}, run, tail))
	case "get":
		run, err := log.Get(args[2])
		emit(run, err)
	case "list":
		var f history.Filter
		if len(args) > 2 {
			if err := json.Unmarshal([]byte(args[2]), &f); err != nil {
				panic(err)
			}
		}
		runs, err := log.List(f)
		emit(runs, err)
	case "prune":
		age, e := strconv.ParseInt(args[2], 10, 64)
		if e != nil {
			panic(e)
		}
		size, e := strconv.ParseInt(args[3], 10, 64)
		if e != nil {
			panic(e)
		}
		now, e := time.Parse(time.RFC3339Nano, args[4])
		if e != nil {
			panic(e)
		}
		emit(true, log.Prune(history.Retention{MaxAge: time.Duration(age), MaxBytes: size}, now))
	case "tail", "follow":
		run, err := log.Get(args[2])
		if err != nil {
			emit(nil, err)
			return
		}
		tail, e := strconv.Atoi(args[3])
		if e != nil {
			panic(e)
		}
		var out bytes.Buffer
		if op == "tail" {
			err = log.WriteOutput(&out, run, tail)
		} else {
			ctx := context.Background()
			if len(args) > 4 {
				ms, e := strconv.Atoi(args[4])
				if e != nil {
					panic(e)
				}
				var cancel context.CancelFunc
				ctx, cancel = context.WithTimeout(ctx, time.Duration(ms)*time.Millisecond)
				defer cancel()
			}
			run, err = log.Follow(ctx, &out, run, tail, time.Millisecond)
		}
		emit(map[string]any{"output": base64.StdEncoding.EncodeToString(out.Bytes()), "run": run}, err)
	case "hold":
		options := history.StartOptions{Dir: "/srv/a", Command: "one", Trigger: history.TriggerCron}
		if len(args) > 2 {
			if err := json.Unmarshal([]byte(args[2]), &options); err != nil {
				panic(err)
			}
		}
		rec, err := log.Start(options)
		if err != nil {
			emit(nil, err)
			return
		}
		emit(map[string]any{"id": rec.ID()}, nil)
		scanner := bufio.NewScanner(input)
		scanner.Buffer(make([]byte, 65536), 4*1024*1024)
		for scanner.Scan() {
			var cmd struct {
				Op, Data, Message string
				Code              int
			}
			if err := json.Unmarshal(scanner.Bytes(), &cmd); err != nil {
				panic(err)
			}
			switch cmd.Op {
			case "out", "err":
				data, e := base64.StdEncoding.DecodeString(cmd.Data)
				if e != nil {
					panic(e)
				}
				writer := rec.Stdout()
				if cmd.Op == "err" {
					writer = rec.Stderr()
				}
				n, e := writer.Write(data)
				emit(n, e)
			case "warn":
				rec.Warn(cmd.Message)
				emit(true, nil)
			case "finish":
				var outcome error
				if cmd.Code != 0 {
					outcome = exec.Command("/bin/sh", "-c", fmt.Sprintf("exit %d", cmd.Code)).Run()
				}
				emit(true, rec.Finish(outcome))
				return
			case "reject":
				emit(true, rec.Reject(errors.New(cmd.Message)))
				return
			case "signal":
				outcome := exec.Command("/bin/sh", "-c", "kill -KILL $$").Run()
				emit(true, rec.Finish(outcome))
				return
			case "spawn":
				emit(true, rec.Finish(errors.New(cmd.Message)))
				return
			case "child":
				child := exec.Command("sleep", "60")
				child.Stdout = os.Stderr
				child.Stderr = os.Stderr
				if err := child.Start(); err != nil {
					panic(err)
				}
				emit(map[string]any{"child": child.Process.Pid}, nil)
			case "abandon":
				os.Exit(0)
			default:
				panic("unknown holder command")
			}
		}
		if err := scanner.Err(); err != nil {
			panic(err)
		}
	default:
		panic("unknown operation")
	}
}
