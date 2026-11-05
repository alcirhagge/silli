FROM rust:1.91-alpine AS build
WORKDIR /src
COPY Cargo.toml ./
COPY src ./src
RUN cargo build --release --bin silli-ponto

FROM alpine:3.22
COPY --from=build /src/target/release/silli-ponto /usr/local/bin/silli-ponto
USER 65534
EXPOSE 47900/udp
CMD ["silli-ponto"]
