#!/usr/bin/env bash
# The installer reads a Windows release .zip with whichever reader the host has: libarchive's
# bsdtar (Windows ships it as System32\tar.exe), else unzip and zipinfo. A Git Bash without
# unzip once failed the release's Windows install verification and every user like it, so each
# reader is driven here through the same install and the same refusals, on a PATH holding only
# the tools the installer needs, and a host with neither is refused naming both.
#
# Off Windows the host is made to read as Windows by a stand-in `uname`. Linux runners ship no
# bsdtar, so there the bsdtar reader runs only where one is installed; macOS and Windows always
# have it, and refuse to pass without it.
set -euo pipefail
# Quiet on success; `--verbose` names each case as it passes.
verbose=false
case "$*" in "") ;; --verbose) verbose=true;; *) echo "usage: scripts/check-install-zip.sh [--verbose]" >&2; exit 2;; esac
say() { if $verbose; then echo "$1"; fi; }
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'echo "check-install-zip: setup failed at line $LINENO: $BASH_COMMAND; next: rerun scripts/check-install-zip.sh and fix that command" >&2' ERR
fail() { echo "check-install-zip: $1; next: $2" >&2; exit 1; }
python_bin=$(command -v python3 || command -v python || true)
[[ -n $python_bin ]] || fail "python3 is required to build the test archives" "install python3"
case $python_bin in
  /* | ?:[\\/]*) ;;
  *) python_bin=$(cd "$(dirname "$python_bin")" && pwd)/$(basename "$python_bin") ;;
esac

windows=false
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) windows=true;; esac
tag=v1.2.3
name="onetaskgraph-$tag-x86_64-pc-windows-msvc.zip"
mkdir -p "$tmp/releases/$tag" "$tmp/canonical/$tag" "$tmp/archives"
printf 'windows payload\n' > "$tmp/onetaskgraph.exe"

"$python_bin" - "$tmp/archives" "$tmp/onetaskgraph.exe" <<'PY'
import sys
import zipfile
from pathlib import Path

out, payload = Path(sys.argv[1]), Path(sys.argv[2]).read_bytes()
def write(name, add):
    with zipfile.ZipFile(out / name, "w", zipfile.ZIP_DEFLATED) as archive:
        add(archive)
write("valid.zip", lambda a: a.writestr("onetaskgraph.exe", payload))
write("unsafe.zip", lambda a: (a.writestr("onetaskgraph.exe", payload), a.writestr("..\\escape", b"unsafe")))
def link(archive):
    member = zipfile.ZipInfo("onetaskgraph.exe")
    member.create_system = 3
    member.external_attr = 0o120777 << 16
    archive.writestr(member, "elsewhere")
write("link.zip", link)
def directory(archive):
    member = zipfile.ZipInfo("onetaskgraph.exe/")
    member.external_attr = (0o40755 << 16) | 0x10
    archive.writestr(member, b"")
    archive.writestr("onetaskgraph.exe/inner", payload)
write("not-regular.zip", directory)
PY

digest() { if command -v sha256sum >/dev/null; then sha256sum "$1" | awk '{print $1}'; else shasum -a 256 "$1" | awk '{print $1}'; fi; }
# Serve one archive under the release name, with a checksum file holding `$2` (default: its digest).
publish() {
  cp "$tmp/archives/$1" "$tmp/releases/$tag/$name"
  printf '%s\n' "${2:-$(digest "$tmp/releases/$tag/$name")  $name}" > "$tmp/canonical/$tag/$name.sha256"
}

# A PATH of the tools the installer runs, and nothing else; readers are added per case.
wrap() { printf '#!/bin/sh\nexec "%s" "$@"\n' "$2" > "$1"; chmod +x "$1"; }
make_path() {
  local dir=$1 tool
  mkdir -p "$dir"
  for tool in awk cp grep install mkdir mktemp rm sed tr sha256sum shasum cygpath; do
    command -v "$tool" >/dev/null && wrap "$dir/$tool" "$(command -v "$tool")"
  done
  if $windows; then wrap "$dir/uname" "$(command -v uname)"
  else printf '#!/bin/sh\ncase "$1" in -s) echo MINGW64_NT-10.0-26100;; -m) echo x86_64;; esac\n' > "$dir/uname"; chmod +x "$dir/uname"
  fi
}
unzip_tool=$(command -v unzip || true)
zipinfo_tool=$(command -v zipinfo || true)
bsdtar_tool=$(command -v bsdtar || true)

# Run the installer on PATH `$1`; `$2` = keep to leave the Windows root visible, else hidden so
# System32\tar.exe cannot be found. Sets `status`; stderr lands in $tmp/error.
install_with() {
  local hide=(-u SYSTEMROOT -u SystemRoot -u WINDIR -u windir)
  [[ $2 == keep ]] && hide=()
  rm -rf "${tmp:?}/bin"
  if env ${hide[@]+"${hide[@]}"} PATH="$1" ONETASKGRAPH_VERSION="$tag" ONETASKGRAPH_RELEASE_BASE_URL="file://$tmp/releases" \
    ONETASKGRAPH_CHECKSUM_BASE_URL="file://$tmp/canonical" ONETASKGRAPH_INSTALL_DIR="$tmp/bin" \
    "$root/scripts/install.sh" >"$tmp/output" 2>"$tmp/error"; then status=0; else status=$?; fi
}
expect_refusal() {
  local reader=$1 path=$2 windows_root=$3 code=$4 message=$5 case_name=$6
  install_with "$path" "$windows_root"
  [[ $status -eq $code ]] || { cat "$tmp/error" >&2; fail "with $reader, $case_name exited $status, expected $code" "inspect the zip branch of scripts/install.sh"; }
  grep -qF "$message" "$tmp/error" || { cat "$tmp/error" >&2; fail "with $reader, $case_name did not say '$message'" "inspect the zip branch of scripts/install.sh"; }
  [[ ! -e "$tmp/bin/onetaskgraph.exe" ]] || fail "with $reader, $case_name still installed a binary" "refuse before installing"
  say "ok: $reader refuses $case_name ($message)"
}
# A copy of PATH `$2` at `$3` whose `$4` fails when its first argument is `$5`.
failing_on() {
  local real=$1 from=$2 to=$3 tool=$4 flag=$5
  cp -R "$from" "$to"
  printf '#!/bin/sh\nif [ "$1" = %s ]; then echo "%s made to fail" >&2; exit 1; fi\nexec "%s" "$@"\n' "$flag" "$tool" "$real" > "$to/$tool"
  chmod +x "$to/$tool"
}
drive() {
  local reader=$1 path=$2 windows_root=$3
  publish valid.zip
  install_with "$path" "$windows_root"
  [[ $status -eq 0 ]] || { cat "$tmp/error" >&2; fail "with $reader, a valid release .zip did not install (exit $status)" "inspect the zip branch of scripts/install.sh"; }
  cmp -s "$tmp/onetaskgraph.exe" "$tmp/bin/onetaskgraph.exe" || fail "with $reader, the installed binary is not the archived one" "inspect extraction"
  say "ok: $reader installs a valid release .zip"
  publish valid.zip "$(printf '%064d first\n%064d second' 0 1)"
  expect_refusal "$reader" "$path" "$windows_root" 65 "exactly one SHA-256 record" "a checksum file with two records"
  publish valid.zip "$(printf '%064d  %s' 0 "$name")"
  expect_refusal "$reader" "$path" "$windows_root" 65 "checksum mismatch" "a checksum mismatch"
  publish unsafe.zip
  expect_refusal "$reader" "$path" "$windows_root" 65 "unsafe member path" "a member path leaving the archive"
  publish link.zip
  expect_refusal "$reader" "$path" "$windows_root" 65 "archive contains a link entry" "a link entry"
  publish not-regular.zip
  expect_refusal "$reader" "$path" "$windows_root" 65 "archive binary is not a regular file" "a binary that is a directory"
}

# The reader `$2` (one of bsdtar, unzip) on PATH `$3`, made to fail reading metadata and extracting.
drive_failures() {
  local reader=$1 kind=$2 path=$3 real=$4 metadata_tool metadata_flag extract_tool extract_flag windows_root
  # A `bsdtar` on PATH comes before System32's, which a native tar.exe needs SYSTEMROOT to run.
  case $kind in
    bsdtar) metadata_tool=bsdtar metadata_flag=-tvf extract_tool=bsdtar extract_flag=-xf windows_root=keep;;
    unzip) metadata_tool=zipinfo metadata_flag=-l extract_tool=unzip extract_flag=-q windows_root=hide;;
  esac
  [[ $kind == unzip ]] && real=$zipinfo_tool
  failing_on "$real" "$path" "$path-no-metadata" "$metadata_tool" "$metadata_flag"
  [[ $kind == unzip ]] && real=$unzip_tool
  failing_on "$real" "$path" "$path-no-extract" "$extract_tool" "$extract_flag"
  publish valid.zip
  expect_refusal "$reader" "$path-no-metadata" "$windows_root" 65 "archive metadata is unreadable" "a failed metadata read"
  expect_refusal "$reader" "$path-no-extract" "$windows_root" 74 "could not extract" "a failed extraction"
}

# unzip and zipinfo, with no bsdtar anywhere the installer looks.
if [[ -n $unzip_tool && -n $zipinfo_tool ]]; then
  make_path "$tmp/path-unzip"
  wrap "$tmp/path-unzip/unzip" "$unzip_tool"
  wrap "$tmp/path-unzip/zipinfo" "$zipinfo_tool"
  drive "unzip and zipinfo" "$tmp/path-unzip" hide
  drive_failures "unzip and zipinfo" unzip "$tmp/path-unzip" "$unzip_tool"
elif $windows; then
  echo "notice: this Git Bash has no unzip and zipinfo, so their reader is driven on the Linux and macOS lanes"
else
  fail "unzip and zipinfo are not installed" "install them; they are the installer's fallback reader"
fi

# bsdtar alone: on Windows the System32 one, found with no unzip or zipinfo on PATH.
make_path "$tmp/path-bsdtar"
if $windows; then
  drive "System32 tar.exe" "$tmp/path-bsdtar" keep
  bsdtar_reader="System32 tar.exe"
  # The System32 tar.exe cannot be wrapped where the installer finds it, so its failures are
  # driven through a `bsdtar` on PATH that runs it.
  system32_tar=$(cygpath -u "${SYSTEMROOT:-${SystemRoot:-${WINDIR:-${windir:-}}}}")/System32/tar.exe
  make_path "$tmp/path-system32"
  drive_failures "System32 tar.exe" bsdtar "$tmp/path-system32" "$system32_tar"
elif [[ -n $bsdtar_tool ]]; then
  wrap "$tmp/path-bsdtar/bsdtar" "$bsdtar_tool"
  drive "bsdtar" "$tmp/path-bsdtar" hide
  drive_failures "bsdtar" bsdtar "$tmp/path-bsdtar" "$bsdtar_tool"
  bsdtar_reader=bsdtar
elif [[ $(uname -s) == Linux ]]; then
  bsdtar_reader=
  echo "notice: no bsdtar on this Linux host, so the bsdtar reader is driven on the macOS and Windows lanes (or install libarchive-tools)"
else
  fail "no bsdtar was found on $(uname -s)" "this platform ships one; find out why it is missing"
fi

# Both present: bsdtar is the one used, so a host's unzip never decides whether an install works.
if [[ -n $bsdtar_reader ]]; then
  cp -R "$tmp/path-bsdtar" "$tmp/path-both"
  printf '#!/bin/sh\necho "unzip was used" >&2\nexit 1\n' > "$tmp/path-both/unzip"
  cp "$tmp/path-both/unzip" "$tmp/path-both/zipinfo"
  chmod +x "$tmp/path-both/unzip" "$tmp/path-both/zipinfo"
  publish valid.zip
  if $windows; then install_with "$tmp/path-both" keep; else install_with "$tmp/path-both" hide; fi
  [[ $status -eq 0 ]] || { cat "$tmp/error" >&2; fail "with $bsdtar_reader and unzip both present, the install did not use $bsdtar_reader" "keep bsdtar ahead of unzip in scripts/install.sh"; }
  say "ok: $bsdtar_reader is preferred over unzip and zipinfo"
fi

# Neither reader: refused before anything is downloaded, naming every missing tool.
make_path "$tmp/path-none"
publish valid.zip
expect_refusal "no reader" "$tmp/path-none" hide 69 "install bsdtar (Windows ships it as %SystemRoot%\\System32\\tar.exe), or both unzip and zipinfo" "a host with neither bsdtar nor unzip and zipinfo"
if [[ -n $unzip_tool ]]; then
  make_path "$tmp/path-unzip-only"
  wrap "$tmp/path-unzip-only/unzip" "$unzip_tool"
  expect_refusal "unzip without zipinfo" "$tmp/path-unzip-only" hide 69 "both unzip and zipinfo" "a host with unzip but no zipinfo"
fi
