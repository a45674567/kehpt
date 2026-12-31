# Context is the tested Linux package's usr/lib/kehpt directory only.
FROM ubuntu:24.04@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
ARG VERSION
LABEL org.opencontainers.image.title="Kehpt" \
      org.opencontainers.image.source="https://github.com/a45674567/kehpt" \
      org.opencontainers.image.version="$VERSION"
COPY . /opt/kehpt/
ENV KEHPT_LIBRAW=/opt/kehpt/libraw_r.so HOME=/tmp/kehpt
USER 65532:65532
WORKDIR /tmp
ENTRYPOINT ["/opt/kehpt/kehpt"]
CMD ["--help"]
