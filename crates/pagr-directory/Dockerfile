# Build from the repo root:
#   docker build -f crates/pagr-directory/Dockerfile -t pagr-directory .
FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p pagr-directory

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --home /data pagr && mkdir -p /data && chown pagr /data
COPY --from=build /src/target/release/pagr-directory /usr/local/bin/pagr-directory
USER pagr
ENV PAGR_DIRECTORY_DB=/data/directory.db PAGR_DIRECTORY_ADDR=0.0.0.0:8090
EXPOSE 8090
CMD ["pagr-directory"]
