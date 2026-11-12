---
title: "Code and Diagrams"
description: "Fenced code blocks and typed Mermaid lowering."
---

# Code and Diagrams

## Fenced Code

```rust
fn main() {
    println!("hello");
}
```

```python
def main():
    print("hello")
```

```
A fence with no language at all.
```

## Flowchart

```mermaid
graph TD
    A[Start] --> B{Decision}
    B -->|yes| C[Compile]
    B -->|no| D[Refuse]
    C --> E[Done]
    D --> E
```

## Sequence

```mermaid
sequenceDiagram
    Author->>Compiler: markdown
    Compiler->>Runtime: UIScreen
    Runtime-->>Author: pixels
```

## Unsupported Diagram

```mermaid
gantt
    title A schedule the lowerer does not support
```
