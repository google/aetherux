---
title: "Prose and Headings"
description: "Inline formatting, heading anchors and slug deduplication."
tags:
  - reference
---

# Prose and Headings

An opening paragraph with *emphasis*, **strong**, ~~strikethrough~~ and
`inline_code()` all in one run, plus a soft
break in the middle of a sentence.

## Call `build()` for **fast** [docs](/docs/guide)

A heading that carries inline code, bold text and an in-app link. All three
have to survive as child nodes.

## Setup

First section.

## Setup

A second section with the same title, so the anchor has to be deduplicated.

### Custom Anchor {#pinned-anchor}

An explicit `{#id}` attribute wins over the derived slug.

#### Fourth Level

##### Fifth Level

###### Sixth Level

A paragraph with a hard break at the end of this line,  
followed by the continuation.
