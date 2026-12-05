# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

# The fonts the renderer, its tests, and the toolchain package use, at
# `fonts/<file>`: copies of //deps/fonts, so they are at the same path in every
# build. README.md says which license (`LICENSE-*.txt`) covers each.

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

licenses(["notice"])

FONTS = [
    "LICENSE-Apache.txt",
    "LICENSE-OFL.txt",
    "MaterialIcons-Extended.ttf",
    "MaterialSymbolsOutlined[FILL,GRAD,opsz,wght].ttf",
    "MaterialSymbolsRounded[FILL,GRAD,opsz,wght].ttf",
    "MaterialSymbolsSharp[FILL,GRAD,opsz,wght].ttf",
    "NotoColorEmoji.ttf",
    "NotoEmoji[wght].ttf",
    "NotoNaskhArabic[wght].ttf",
    "NotoSansHebrew[wdth,wght].ttf",
    "NotoSansJP[wght].ttf",
    "NotoSansKR[wght].ttf",
    "NotoSansMath-Regular.ttf",
    "NotoSansMono[wdth,wght].ttf",
    "NotoSansSC[wght].ttf",
    "NotoSansSymbols2-Regular.ttf",
    "NotoSansSymbols[wght].ttf",
    "NotoSansTC[wght].ttf",
    "NotoSerif[wdth,wght].ttf",
    "Roboto-Bold.ttf",
    "Roboto-Italic.ttf",
    "Roboto-Medium.ttf",
    "Roboto-Regular.ttf",
    "RobotoStatic-Regular.ttf",
]

[
    genrule(
        name = font.replace("[", "_").replace("]", "").replace(",", "_") + "_copy",
        srcs = ["//deps/fonts:" + font],
        outs = [font],
        cmd = "cp $< $@",
    )
    for font in FONTS
]

filegroup(
    name = "fonts",
    srcs = FONTS + ["README.md"],
)

exports_files(["README.md"])
