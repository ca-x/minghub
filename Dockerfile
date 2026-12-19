FROM node:24-trixie-slim AS web
WORKDIR /src/web
COPY web/package*.json ./
RUN npm ci && npm install -g @bufbuild/buf@1.76.0
COPY web/ ./
COPY logo.png ../logo.png
RUN npm run build

FROM rust:1-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends protobuf-compiler python3 curl && rm -rf /var/lib/apt/lists/*
COPY --from=web /usr/local/ /usr/local/
WORKDIR /src
COPY upstream.rev ./
COPY scripts/prepare.py scripts/
RUN python3 scripts/prepare.py
COPY Cargo.* buf.yaml ./
COPY rust/app/ rust/app/
COPY crates/ming-proto/ crates/ming-proto/
COPY --from=web /src/web/dist web/dist
RUN cargo build --release --locked && mkdir -p /out/$(dpkg --print-architecture) && cp target/release/minghub /out/$(dpkg --print-architecture)/

FROM scratch AS binaries
COPY --from=build /out/ /

FROM debian:trixie-slim
ARG TARGETARCH
RUN mkdir /data && chown 65532:65532 /data
COPY --from=binaries /${TARGETARCH}/minghub /usr/local/bin/minghub
COPY LICENSE /usr/share/doc/minghub/LICENSE
WORKDIR /data
USER 65532:65532
ENV MINGHUB_HTTP=0.0.0.0:8080
EXPOSE 8080/tcp 22020/tcp 11010/tcp 11010/udp
ENTRYPOINT ["/usr/local/bin/minghub"]
