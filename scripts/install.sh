#!/bin/sh
set -eu

repo=nickderobertis/onetaskgraph
canonical="https://github.com/$repo/releases/download"
version=${ONETASKGRAPH_VERSION:-}
install_dir=${ONETASKGRAPH_INSTALL_DIR:-"$HOME/.local/bin"}
release_base=${ONETASKGRAPH_RELEASE_BASE_URL:-$canonical}
checksum_base=${ONETASKGRAPH_CHECKSUM_BASE_URL:-$canonical}

die() { code=$1; shift; printf 'error: %s\nnext: run scripts/install.sh --help or choose another documented install method\n' "$*" >&2; exit "$code"; }
source_identity() {
  case "$1" in
    file://*) printf '%s\n' "${1#file://}";;
    http://*|https://*) printf '%s\n' "$1" | sed -E 's#^([a-zA-Z][a-zA-Z0-9+.-]*://[^/]+).*#\1#';;
    *) die 64 "download base must use https://, http://, or file://";;
  esac
}
# file:///C:/dir names a Windows drive; Git Bash and Cygwin read it as C:/dir, not /C:/dir.
local_path() {
  path=${1#file://}
  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) case "$path" in /[A-Za-z]:/*) path=${path#/};; esac;;
  esac
  printf '%s\n' "$path"
}
download() { case "$1" in file://*) cp "$(local_path "$1")" "$2";; *) curl -fsSL "$1" -o "$2";; esac; }
# libarchive's bsdtar reads a .zip. Windows ships it as System32\tar.exe, which Git Bash's own
# GNU tar shadows on PATH, so it is found there by name; unzip and zipinfo, which some Git Bash
# installations lack, are the fallback.
zip_bsdtar() {
  if command -v bsdtar >/dev/null 2>&1; then command -v bsdtar; return 0; fi
  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*)
      windows_root=${SYSTEMROOT:-${SystemRoot:-${WINDIR:-${windir:-}}}}
      [ -n "$windows_root" ] && command -v cygpath >/dev/null 2>&1 || return 1
      candidate="$(cygpath -u "$windows_root")/System32/tar.exe"
      [ -f "$candidate" ] && printf '%s\n' "$candidate";;
    *) return 1;;
  esac
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --version|--to|--archive-base-url) [ "$#" -ge 2 ] || die 64 "$1 requires a value";;
  esac
  case "$1" in
    --version) version=$2; shift 2;;
    --to) install_dir=$2; shift 2;;
    --archive-base-url) release_base=$2; shift 2;;
    --help) printf 'usage: install.sh [--version vX.Y.Z] [--to DIR] [--archive-base-url URL]\nexit codes: 64 usage; 65 integrity; 69 unavailable platform/download; 74 installation failure\n'; exit 0;;
    *) die 64 "unknown option: $1";;
  esac
done
[ -n "$install_dir" ] || die 64 "installation directory must not be empty"
case "$install_dir" in -*) die 64 "installation directory must not begin with '-': $install_dir";; esac
if [ -z "$version" ]; then
  body=$(curl -fsSL "https://api.github.com/repos/$repo/releases/latest") || die 69 "could not resolve the latest GitHub Release"
  version=$(printf '%s\n' "$body" | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n1)
fi
printf '%s\n' "$version" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?(\+[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$' || die 64 "unsupported release tag: $version"

case "$(uname -s):$(uname -m)" in
  Linux:x86_64|Linux:amd64) target=x86_64-unknown-linux-gnu; ext=tar.gz; binary=onetaskgraph;;
  Linux:aarch64|Linux:arm64) target=aarch64-unknown-linux-gnu; ext=tar.gz; binary=onetaskgraph;;
  Darwin:x86_64) die 69 "Intel macOS is no longer supported; onetaskgraph releases macOS binaries for Apple Silicon only. On this machine, build it with 'cargo install onetaskgraph'";;
  Darwin:arm64|Darwin:aarch64) target=aarch64-apple-darwin; ext=tar.gz; binary=onetaskgraph;;
  MINGW*:x86_64|MSYS*:x86_64|CYGWIN*:x86_64) target=x86_64-pc-windows-msvc; ext=zip; binary=onetaskgraph.exe;;
  *) die 69 "no prebuilt binary for $(uname -s) $(uname -m)";;
esac

if [ "$ext" = zip ]; then
  zip_tar=$(zip_bsdtar) || zip_tar=
  if [ -z "$zip_tar" ] && ! { command -v unzip >/dev/null 2>&1 && command -v zipinfo >/dev/null 2>&1; }; then
    die 69 "no tool to read a .zip archive is installed: install bsdtar (Windows ships it as %SystemRoot%\\System32\\tar.exe), or both unzip and zipinfo"
  fi
fi
name="onetaskgraph-${version}-${target}.${ext}"
archive_url="${release_base%/}/${version}/${name}"
checksum_url="${checksum_base%/}/${version}/${name}.sha256"
if [ "$(source_identity "$release_base")" = "$(source_identity "$checksum_base")" ] && [ "$(source_identity "$release_base")" != "$(source_identity "$canonical")" ]; then
  die 65 "checksum shares the mirror's origin; refusing a mirror-controlled trust root"
fi
tmp=$(mktemp -d) || die 74 "could not create a temporary directory"
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
download "$archive_url" "$tmp/$name" || die 69 "download failed: $archive_url"
download "$checksum_url" "$tmp/$name.sha256" || die 69 "checksum download failed: $checksum_url"
records=$(awk 'NF { count++ } END { print count+0 }' "$tmp/$name.sha256")
[ "$records" -eq 1 ] || die 65 "checksum file must contain exactly one SHA-256 record"
expected=$(awk 'NF {print $1}' "$tmp/$name.sha256")
printf '%s\n' "$expected" | grep -Eq '^[0-9A-Fa-f]{64}$' || die 65 "checksum file does not contain one SHA-256 digest"
if command -v sha256sum >/dev/null 2>&1; then actual=$(sha256sum "$tmp/$name" | awk '{print $1}'); elif command -v shasum >/dev/null 2>&1; then actual=$(shasum -a 256 "$tmp/$name" | awk '{print $1}'); else die 69 "no SHA-256 implementation is installed"; fi
[ "$actual" = "$expected" ] || die 65 "checksum mismatch for $name"
mkdir -p "$tmp/unpack" "$install_dir" || die 74 "could not create the installation directory: $install_dir"
case "$ext" in
  tar.gz)
    members=$(tar -tzf "$tmp/$name") || die 65 "archive is unreadable: $name"
    metadata=$(tar -tvzf "$tmp/$name") || die 65 "archive metadata is unreadable: $name"
    links=$(printf '%s\n' "$metadata" | awk '$1 ~ /^[lh]/ { print }')
    ;;
  zip)
    if [ -n "$zip_tar" ]; then
      members=$("$zip_tar" -tf "$tmp/$name") || die 65 "archive is unreadable: $name"
      metadata=$("$zip_tar" -tvf "$tmp/$name") || die 65 "archive metadata is unreadable: $name"
      members=$(printf '%s\n' "$members" | tr -d '\r')
      metadata=$(printf '%s\n' "$metadata" | tr -d '\r')
    else
      members=$(unzip -Z1 "$tmp/$name") || die 65 "archive is unreadable: $name"
      metadata=$(zipinfo -l "$tmp/$name") || die 65 "archive metadata is unreadable: $name"
    fi
    links=$(printf '%s\n' "$metadata" | awk '$1 ~ /^[lh]/ { print }')
    ;;
esac
printf '%s\n' "$members" | awk '/^[\\\/]/ || /^[A-Za-z]:/ || /(^|[\\\/])\.\.($|[\\\/])/ { bad=1 } END { exit bad }' || die 65 "archive contains an unsafe member path"
[ -z "$links" ] || die 65 "archive contains a link entry"
case "$ext" in tar.gz) tar -xzf "$tmp/$name" -C "$tmp/unpack" || die 74 "could not extract $name";; zip) if [ -n "$zip_tar" ]; then "$zip_tar" -xf "$tmp/$name" -C "$tmp/unpack"; else unzip -q "$tmp/$name" -d "$tmp/unpack"; fi || die 74 "could not extract $name";; esac
[ -f "$tmp/unpack/$binary" ] && [ ! -L "$tmp/unpack/$binary" ] || die 65 "archive binary is not a regular file"
install -m 755 "$tmp/unpack/$binary" "$install_dir/$binary" || die 74 "could not install into $install_dir"
printf 'installed %s to %s\n' "$version" "$install_dir/$binary"
