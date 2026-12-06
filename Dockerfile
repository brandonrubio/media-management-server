# Production image: build with the Rust toolchain, run on a slim Debian base.
FROM rust:1-bookworm AS build
WORKDIR /src

COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN cargo build --release --locked -p media-server

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --no-create-home media \
    && mkdir /data && chown media /data
COPY --from=build /src/target/release/media-server /usr/local/bin/media-server
USER media
ENV MEDIA_BIND=0.0.0.0:8080 \
    MEDIA_DATA_DIR=/data
EXPOSE 8080
VOLUME ["/data"]
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s CMD ["media-server", "healthcheck"]
ENTRYPOINT ["media-server"]
