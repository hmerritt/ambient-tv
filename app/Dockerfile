FROM node:24-bookworm

COPY --from=oven/bun:1.5.0-slim /usr/local/bin/bun /usr/local/bin/bun

ENV ANDROID_HOME=/android-sdk
ENV ANDROID_SDK_ROOT=$ANDROID_HOME \
    PATH=$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$PATH \
    EAS_NO_VCS=1

RUN apt-get update \
    && apt-get install -y --no-install-recommends openjdk-17-jdk-headless unzip wget \
    && rm -rf /var/lib/apt/lists/* \
    && ln -s /usr/local/bin/bun /usr/local/bin/bunx

RUN wget -q https://dl.google.com/android/repository/commandlinetools-linux-17093898_latest.zip -O /tmp/tools.zip \
    && echo "c71a5ad028f8cd0ed744b0876beb0007f93d082a7ba3e215685bb2b6420da9d3  /tmp/tools.zip" | sha256sum -c - \
    && mkdir -p "$ANDROID_HOME/cmdline-tools" \
    && unzip -q /tmp/tools.zip -d /tmp \
    && mv /tmp/cmdline-tools "$ANDROID_HOME/cmdline-tools/latest" \
    && rm /tmp/tools.zip \
    && sdkmanager "platform-tools" "platforms;android-37.0" "build-tools;37.0.0"

WORKDIR /project/app
VOLUME ["/project/app"]

CMD ["tail", "-f", "/dev/null"]
