# The site, served by Facile itself (for Heroku or any host of containers).
FROM debian:trixie-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/* \
 && curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh -s -- --dir /usr/local/bin \
 && rythme install facile \
 && useradd --create-home vyron
WORKDIR /app
COPY site/ .
USER vyron
ENV FACILE_ENV=production PORT=8080
EXPOSE 8080
CMD ["facile", "serve", "."]
