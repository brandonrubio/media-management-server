# Production image: build with the Rust toolchain, run on a slim Debian base.
FROM rust:1-bookworm AS build
WORKDIR /src

# Build dependencies first so they are cached between code changes.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src

COPY src src
COPY static static
RUN touch src/main.rs && cargo build --release --locked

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
