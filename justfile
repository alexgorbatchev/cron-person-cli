set dotenv-load := false

mod rust "rust/justfile"
mod scripts "scripts/justfile"
mod web "web/justfile"

default:
    @just --list

build:
    just scripts build

run *args: build
    just scripts run-built {{ args }}

run-ai *args: build
    just scripts run-built-ai {{ args }}

install:
    just scripts install

clean:
    rm -rf bin dist coverage.out

dev-bootstrap dotfiles_dir=(env("HOME") / ".dotfiles"):
    just scripts dev-bootstrap {{ quote(dotfiles_dir) }}

setup:
    just scripts setup
    just web setup

dashboard-build:
    just web setup
    just web check
    just web build

test:
    just scripts test
    just rust reference test
    just rust test
    just web test

test-affected base="":
    just scripts test-affected {{ quote(base) }}

test-go-reference:
    just rust reference test-go

test-daemon *args:
    just rust reference daemon {{ args }}

bench:
    just rust reference capacity

verify-release tag:
    just scripts verify-release {{ quote(tag) }}

coverage unit="all" *args:
    just scripts coverage {{ quote(unit) }} {{ args }}

lint:
    just rust lint
    just web typecheck

vet: lint

fmt:
    just rust fmt

fmt-check:
    just rust fmt-check

check:
    just scripts check
    just rust reference check
    just rust fmt-check
    just rust lint
    just web check
    just coverage

vuln:
    just scripts vuln
    just rust reference vuln-go

rust-app-qualification evidence tool:
    just rust reference application-qualification {{ quote(evidence) }} {{ quote(tool) }}
