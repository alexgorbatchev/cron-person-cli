ARG GO_VERSION
FROM golang:${GO_VERSION}-bookworm
RUN apt-get update \
 && apt-get install -y --no-install-recommends fish zsh \
 && rm -rf /var/lib/apt/lists/*
