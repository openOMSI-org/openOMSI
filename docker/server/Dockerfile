# syntax=docker/dockerfile:1.7
# The openOMSI dedicated server on Linux: openomsi-server, a program of its own with no
# window, no sound and no graphics (it links only the C library), kept running by
# openomsi-server-launcher in its terminal mode. Build from the repository root:
#   docker build -f docker/server/Dockerfile -t openomsi-server .
# or with docker compose (docker/server/docker-compose.yml). It needs an OMSI 2 installation
# mounted at /omsi (read only) to start; see docker/server/README.md.

FROM rust:1-bookworm AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends python3 cmake pkg-config libssl-dev \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
# (no .git in the context: the version is given, else VERSION's number)
ARG OPENOMSI_VERSION=""
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    export OPENOMSI_VERSION="${OPENOMSI_VERSION:-$(tr -d ' \r\n' < VERSION)}" \
 && cargo build --locked --release -p omsi-server --bin openomsi-server --bin openomsi-server-launcher \
 && mkdir -p /out \
 && cp target/release/openomsi-server target/release/openomsi-server-launcher /out/ \
 && python3 scripts/stage-notices.py /out \
 && strip --strip-debug /out/openomsi-server /out/openomsi-server-launcher \
 && ldd /out/openomsi-server \
 && install -m 755 scripts/server/openomsi /out/openomsi

FROM debian:bookworm-slim
# (the programs need only the C library); certificates for the tunnel and METAR, curl for
# the health check
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /out/ /opt/openomsi/
ENV OMSI_ROOT=/omsi \
    OPENOMSI_SERVER_CFG=/server/server.cfg \
    OPENOMSI_SERVER_BIN=/opt/openomsi/openomsi-server
# the players' buses (lan-store), the logs and the server's data: a volume, so they outlive
# the container
VOLUME ["/root/.openomsi"]
# UDP: the session; TCP on the same number: the mods (and players' buses); TCP 27025: the web
# gateway (status, icon, WebSocket players)
EXPOSE 27015/udp 27015/tcp 27025/tcp
HEALTHCHECK --interval=30s --timeout=5s --start-period=10m CMD curl -fsS http://127.0.0.1:27025/status >/dev/null || exit 1
# the launcher's terminal mode: the server's output to Docker's log, the server started again
# after a crash (run with an init, `init: true` in compose, so `docker stop` reaches it)
ENTRYPOINT ["/opt/openomsi/openomsi-server-launcher", "--cli"]
