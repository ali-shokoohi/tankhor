FROM artifactory.services.didenegar.local/hub/rust:1.98.1-bookworm@sha256:93ce27a88655056a51dbdd8f5f2d7ddc071c7b0070fb288a37b5a285fc83971e AS builder
WORKDIR /build
ENV SQLX_OFFLINE=true CARGO_INCREMENTAL=0
COPY Cargo.toml Cargo.lock ./
COPY .sqlx/ .sqlx/
COPY crates/ crates/
RUN cargo build --release --locked -p app --bin app --no-default-features

FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
COPY --from=builder /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=builder /build/target/release/app /usr/local/bin/tankhor
USER 65532:65532
ENV TANKHOR_ENV=production TANKHOR_ADAPTERS=real
ENTRYPOINT ["/usr/local/bin/tankhor"]
CMD ["serve"]
