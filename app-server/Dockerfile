FROM node:24-bookworm-slim

# Create app directory
WORKDIR /app

COPY package.json package-lock.json ./
RUN npm ci --omit=dev

# Bundle app source
COPY index.js ./
COPY /lib ./lib

ENV PORT=8000
EXPOSE 8000

CMD [ "node", "index.js" ]
