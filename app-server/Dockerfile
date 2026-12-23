FROM oven/bun:1.5.0-slim

WORKDIR /app

COPY package.json bun.lock ./
RUN bun install --frozen-lockfile --production

COPY index.js ./
COPY lib ./lib

USER bun
ENV PORT=8000
EXPOSE 8000

CMD ["bun", "index.js"]
