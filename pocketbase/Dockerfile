FROM alpine:3.22
ARG PB_VERSION
ARG TARGETARCH
RUN apk add --no-cache ca-certificates unzip wget \
 && cd /tmp \
 && f="pocketbase_${PB_VERSION}_linux_${TARGETARCH:-amd64}.zip" \
 && url="https://github.com/pocketbase/pocketbase/releases/download/v${PB_VERSION}" \
 && wget -q "$url/$f" "$url/checksums.txt" \
 && grep " $f\$" checksums.txt | sha256sum -c - \
 && unzip "$f" pocketbase -d /pb \
 && rm -rf /tmp/* \
 && adduser -D -u 10002 pb \
 && mkdir -p /pb/pb_data && chown pb /pb/pb_data
USER pb
COPY public /pb/pb_public
EXPOSE 8090
CMD ["/pb/pocketbase", "serve", "--http=0.0.0.0:8090", "--dir=/pb/pb_data"]
