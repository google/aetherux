licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files(glob(["*"]))

filegroup(
    name = "styles_files",
    srcs = glob(["*"]),
)

filegroup(
    name = "theme_css",
    srcs = [
        "global.css",
        "global.web.css",
        "theme.css",
        "theme.web.css",
    ],
)
