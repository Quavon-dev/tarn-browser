#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Writes packaging/third-party-licenses.txt (macOS: app, Chromium helper and CLI bridge, normal dependencies on
# aarch64-apple-darwin), packaging/third-party-licenses-windows.txt (app and CLI bridge on x86_64-pc-windows-msvc),
# -linux.txt (linux/ and the CLI bridge on x86_64-unknown-linux-gnu), -ios.txt and -android.txt (mobile/ on aarch64),
# -desktop.txt, -desktop-windows.txt and -desktop-linux.txt (desktop/ and the CLI bridge, with Rune, its fonts and the icons):
# every crate compiled into the release with its licence and the licence files it ships; for an MIT or Apache-2.0 crate without licence files those texts follow at the end. --check fails when the committed file is out of date.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out=""
trap '[[ -z "$out" ]] || rm -f "$out.tmp"' EXIT

rows() {
  cargo metadata --manifest-path "$root/${4:-Cargo.toml}" --format-version 1 --locked \
    --filter-platform "$1" ${2:+--features "$2"} \
    | jq -r --arg roots "$3" --arg vendor "$root/vendor/" '
      (.resolve.nodes | map({key: .id, value: [.deps[] | select(any(.dep_kinds[]; .kind == null)) | .pkg]}) | from_entries) as $graph
      | .workspace_members as $members
      | ($roots | split(" ")) as $names | [.packages[] | select(.name as $n | $names | index($n)) | .id] as $roots
      | ([$roots, {}] | until(.[0] | length == 0;
          .[0][0] as $id | if .[1][$id] then [.[0][1:], .[1]] else [.[0][1:] + $graph[$id], .[1] + {($id): true}] end)
        | .[1]) as $used
      | .packages[] | select($used[.id] and (.source != null or (.manifest_path | startswith($vendor))) and (.id as $id | $members | index($id) | not))
      | [.name, .version, (.license // "see licence files"), (.repository // if .source then "https://crates.io/crates/\(.name)/\(.version)" else "https://github.com/anomalyco/rune" end), ((.authors | join(", ")) | if . == "" then "-" else . end), (.manifest_path | sub("/Cargo.toml$"; ""))] | @tsv'
}

# $5: more roots, from the root workspace, for a client whose own workspace does not build them.
generate() {
  { rows "$1" "$2" "$3" "${4:-}"; [[ -z "${5:-}" ]] || rows "$1" "" "$5"; } \
    | LC_ALL=C sort -u -t$'\t' -k1,1 -k2,2V \
    | while IFS=$'\t' read -r name version license repository authors dir; do
        printf '=====\n%s %s\nLicence: %s\n' "$name" "$version" "$license"
        printf 'Source: %s\n' "$repository"
        depth=1
        # Rune's crates keep their fonts' licences beside the fonts.
        [[ "$dir" != "$root"/vendor/rune/crates/* ]] || depth=2
        files="$(find "$dir" -maxdepth "$depth" -type f \( -iname 'licen[cs]e*' -o -iname 'copying*' -o -iname 'notice*' -o -iname 'copyright*' -o -name 'THIRD_PARTY_NOTICES*' -o -name '*-LICENSE.txt' \) | LC_ALL=C sort)"
        if [[ -z "$files" ]]; then
          if [[ "$authors" != - ]]; then printf 'Authors: %s\n' "$authors"; else printf 'Copyright holders: see Source.\n'; fi
          if [[ "$license" =~ MIT|Apache-2\.0 ]]; then
            printf '(The crate ships no licence file; the licence named above applies, its text is at the end.)\n'
          else
            printf '(The crate ships no licence file; see Source.)\n'
          fi
        else
          while IFS= read -r file; do printf '\n--- %s ---\n' "$(basename "$file")"; tr -d '\r' < "$file"; printf '\n'; done <<<"$files"
        fi
      done
}

bundled() {
  printf '=====\nRune %s\nLicence: MIT\nSource: https://github.com/anomalyco/rune, with the changes in vendor/README.md\n' "$(cut -c1-12 "$root/vendor/rune/REVISION")"
  for file in LICENSE THIRD_PARTY_NOTICES.md; do printf '\n--- %s ---\n' "$file"; cat "$root/vendor/rune/$file"; printf '\n'; done
  printf '=====\nLucide icons\nLicence: ISC and MIT\nSource: https://lucide.dev\n\n'
  cat "$root/crates/ui/icons/LICENSE"
  printf '\n=====\nSimple Icons (logos of browsers, search engines and sites)\nLicence: CC0-1.0\nSource: https://simpleicons.org\n\n'
  sed 1,2d "$root/crates/ui/brands/README.md"
  printf '\n'
}

write() {
  out="$root/packaging/$1"
  {
  printf 'Third-party software in Tarn\n\n%s Rust crates:\n\n' "$2"
  generate "$3" "${4:-}" "$5" "${6:-}" "${7:-}"
  [[ "${6:-}" != desktop/Cargo.toml ]] || bundled
  printf '=====\nMIT licence text, for the crates above that ship none (copyright: the authors named there or at their Source)\n\n'
  sed '1,/^Copyright/d' "$root/packaging/licenses/MIT.txt" | sed '1{/^$/d;}'
  printf '\n=====\nApache License 2.0 text, for the crates above that ship none\n\n'
  cat "$root/packaging/licenses/Apache-2.0.txt"
  } > "$out.tmp"
  if [[ "$check" == --check ]]; then
    cmp -s "$out.tmp" "$out" || { echo "packaging/$1 is out of date: run scripts/third-party-licenses.sh" >&2; exit 1; }
    rm "$out.tmp"
  else
    mv "$out.tmp" "$out"
  fi
}

check="${1:-}"
write third-party-licenses.txt $'Chromium and the Chromium Embedded Framework: Chromium-CREDITS.html and CEF-LICENSE.txt.\nSparkle: Sparkle-LICENSE.txt.' \
  aarch64-apple-darwin app/chromium,chromium-helper/chromium "app chromium-helper cli-bridge"
write third-party-licenses-windows.txt $'Chromium and the Chromium Embedded Framework: Chromium-CREDITS.html and CEF-LICENSE.txt.
The Microsoft Visual C++ runtime (vcruntime140.dll), redistributed under the Visual Studio license terms.' \
  x86_64-pc-windows-msvc "" "app cli-bridge"
write third-party-licenses-linux.txt 'WebKitGTK, GTK and the other system libraries come from your distribution under their own licences.' \
  x86_64-unknown-linux-gnu "" tarn-linux linux/Cargo.toml cli-bridge
write third-party-licenses-desktop.txt $'Chromium and the Chromium Embedded Framework: Chromium-CREDITS.html and CEF-LICENSE.txt.\nSparkle: Sparkle-LICENSE.txt.' \
  aarch64-apple-darwin "" tarn-desktop desktop/Cargo.toml cli-bridge
write third-party-licenses-desktop-windows.txt $'Chromium and the Chromium Embedded Framework: Chromium-CREDITS.html and CEF-LICENSE.txt.
The Microsoft Visual C++ runtime (vcruntime140.dll), redistributed under the Visual Studio license terms.' \
  x86_64-pc-windows-msvc "" tarn-desktop desktop/Cargo.toml cli-bridge
write third-party-licenses-desktop-linux.txt 'WebKitGTK, GTK and the other system libraries come from your distribution under their own licences.' \
  x86_64-unknown-linux-gnu "" tarn-desktop desktop/Cargo.toml cli-bridge
write third-party-licenses-ios.txt 'WebKit and the system frameworks are part of iOS.' \
  aarch64-apple-ios "" tarn-mobile mobile/Cargo.toml
write third-party-licenses-android.txt $'Android System WebView and the system libraries are part of Android.
Java libraries (releaseRuntimeClasspath of mobile/android/host), each under the Apache License 2.0, its text at the end:
androidx.activity:{activity,activity-compose,activity-ktx} 1.12.4, androidx.annotation:{annotation,annotation-jvm}
1.9.1, androidx.annotation:annotation-experimental 1.4.1, androidx.arch.core:{core-common,core-runtime} 2.2.0,
androidx.autofill:autofill 1.0.0, androidx.collection:{collection,collection-jvm,collection-ktx} 1.5.0,
androidx.compose.animation:{animation,animation-android,animation-core,animation-core-android} 1.11.4,
androidx.compose.foundation:{foundation,foundation-android,foundation-layout,foundation-layout-android} 1.11.4,
androidx.compose.runtime:{runtime,runtime-android,runtime-annotation,runtime-annotation-android,runtime-retain,runtime-retain-android,runtime-saveable,runtime-saveable-android}
1.11.4,
androidx.compose.ui:{ui,ui-android,ui-geometry,ui-geometry-android,ui-graphics,ui-graphics-android,ui-text,ui-text-android,ui-unit,ui-unit-android,ui-util,ui-util-android}
1.11.4, androidx.concurrent:concurrent-futures 1.1.0, androidx.core:{core,core-ktx} 1.16.0,
androidx.core:core-viewtree 1.0.0, androidx.customview:customview-poolingcontainer 1.0.0,
androidx.documentfile:documentfile 1.0.0, androidx.dynamicanimation:dynamicanimation 1.0.0, androidx.emoji2:emoji2
1.4.0, androidx.graphics:graphics-path 1.0.1, androidx.interpolator:interpolator 1.0.0,
androidx.legacy:legacy-support-core-utils 1.0.0,
androidx.lifecycle:{lifecycle-common,lifecycle-common-jvm,lifecycle-livedata,lifecycle-livedata-core,lifecycle-livedata-core-ktx,lifecycle-process,lifecycle-runtime,lifecycle-runtime-android,lifecycle-runtime-compose,lifecycle-runtime-compose-android,lifecycle-runtime-ktx,lifecycle-runtime-ktx-android,lifecycle-viewmodel,lifecycle-viewmodel-android,lifecycle-viewmodel-ktx,lifecycle-viewmodel-savedstate,lifecycle-viewmodel-savedstate-android}
2.9.4, androidx.loader:loader 1.0.0, androidx.localbroadcastmanager:localbroadcastmanager 1.0.0,
androidx.navigationevent:{navigationevent,navigationevent-android,navigationevent-compose,navigationevent-compose-android}
1.0.2, androidx.print:print 1.0.0, androidx.profileinstaller:profileinstaller 1.4.0,
androidx.savedstate:{savedstate,savedstate-android,savedstate-compose,savedstate-compose-android,savedstate-ktx}
1.3.2, androidx.startup:startup-runtime 1.1.1, androidx.swiperefreshlayout:swiperefreshlayout 1.1.0,
androidx.tracing:tracing 1.2.0, androidx.transition:transition 1.6.0, androidx.versionedparcelable:versionedparcelable
1.1.1, androidx.webkit:webkit 1.18.0, androidx.window:{window,window-core,window-core-android} 1.5.0
(Copyright The Android Open Source Project);
org.jetbrains:annotations 23.0.0, org.jetbrains.kotlin:kotlin-stdlib 2.3.21,
org.jetbrains.kotlinx:{kotlinx-coroutines-android,kotlinx-coroutines-core,kotlinx-coroutines-core-jvm} 1.9.0,
org.jetbrains.kotlinx:{kotlinx-serialization-core,kotlinx-serialization-core-jvm} 1.7.3
(Copyright JetBrains s.r.o. and Kotlin Programming Language contributors);
com.google.guava:listenablefuture 1.0 (Copyright The Guava Authors); org.jspecify:jspecify 1.0.0 (Copyright The JSpecify Authors).' \
  aarch64-linux-android "" tarn-mobile-android mobile/Cargo.toml
