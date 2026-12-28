#!/bin/sh
# Ricompila src-tauri/assets/onyx-overlay.jar (Linux: openjdk-8-jdk, liblwjgl-java). Usa l’ASM interno di Java 8.).
set -e
cd "$(dirname "$0")"
JDK=${JDK:-/usr/lib/jvm/java-8-openjdk-amd64}
CP=${CP:-/usr/share/java/lwjgl.jar:/usr/share/java/lwjgl_util.jar}
rm -rf out && mkdir -p out ../src-tauri/assets
"$JDK/bin/javac" -XDignore.symbol.file -encoding UTF-8 -source 8 -target 8 -cp "$CP" -d out src/dev/onyx/*.java
(cd out && printf 'Premain-Class: dev.onyx.Agent\n' > manifest && "$JDK/bin/jar" cfm ../../src-tauri/assets/onyx-overlay.jar manifest dev)
rm -rf out
