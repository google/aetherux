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

"""The d3-live package's bundles (`chart_live/packages/d3-live`).

Built from npm: `cd chart_live/packages/d3-live && npm install && npm run build`
writes them to the package's `dist/`.
"""

def d3_live_bundles():
    """Declares the package's bundle targets (`compile_d3_live_*`) and sources."""
    native.filegroup(
        name = "oss_sources",
        srcs = native.glob(
            ["**/*"],
            exclude = [
                "dist/**",
                "node_modules/**",
            ],
        ),
    )

    native.filegroup(
        name = "ts_srcs",
        srcs = native.glob(["src/**/*.ts"]),
    )

    CHUNK_IDS = [
        "geo",
        "chromatic",
        "delaunay",
        "hierarchy",
        "force",
        "behaviors",
        "data",
    ]

    # Bundles built from npm (`cd chart_live/packages/d3-live && npm install && npm run build`).
    _CORE_BUNDLES = {
        "compile_d3_live_engine": "dist/d3-live-engine.min.js",
        "compile_d3_live_esm": "dist/d3-live.min.mjs",
        "compile_d3_live_core": "dist/d3-live-core.min.mjs",
        "compile_d3_live_sample_chart": "dist/d3-live-sample-chart.min.mjs",
        "compile_d3_live_element": "dist/d3-live-element.min.mjs",
        "compile_d3_live_interaction": "dist/d3-live-interaction.min.mjs",
        "compile_d3_live_ai": "dist/d3-live-ai.min.mjs",
    }

    native.exports_files(
        list(_CORE_BUNDLES.values()) + [
            "dist/d3-live-ai.iife.js",
        ] + [
            "dist/d3-live-chunk-" + cid + ".min.js"
            for cid in CHUNK_IDS
        ] + [
            "dist/d3-live-chunk-" + cid + ".min.mjs"
            for cid in CHUNK_IDS
        ],
    )

    [
        native.alias(
            name = target,
            actual = path,
        )
        for target, path in _CORE_BUNDLES.items()
    ]

    native.alias(
        name = "compile_d3_live_ai_iife",
        testonly = True,
        actual = "dist/d3-live-ai.iife.js",
    )

    [
        native.alias(
            name = "compile_d3_live_chunk_" + cid,
            actual = "dist/d3-live-chunk-" + cid + ".min.js",
        )
        for cid in CHUNK_IDS
    ]

    [
        native.alias(
            name = "compile_d3_live_chunk_" + cid + "_esm",
            actual = "dist/d3-live-chunk-" + cid + ".min.mjs",
        )
        for cid in CHUNK_IDS
    ]
