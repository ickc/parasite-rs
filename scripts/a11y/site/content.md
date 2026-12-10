---
title: "The fixture: `code` and [links](more/other.md) everywhere"
subtitle: A subtitle with `code`
author: [A. Author, B. Author]
institute: An institute with `code` and [a link](more/other.md)
abstract: |
  An abstract with `code` and [a link](more/other.md).
date: 2026-12-09
description: A description with `code` and [a link](more/other.md).
categories: [one, two]
listing:
  - id: a-table
    contents: "posts/*.md"
    type: table
    fields: [date, title, description]
  - contents: "posts/*.md"
  - id: a-map
    template: _map.ejs.md
    contents: ["posts/*.md", "parts/web.yml"]
    sort: [kind, title]
bibliography: parts/refs.yaml
nocite: "@k"
---

A paragraph with `inline code`, [a link](more/other.md), [a link with
`code`](more/other.md), *emphasis*, **strong**, ==a mark with
[a link](more/other.md) and `code`== and a footnote.[^1]

[^1]: A footnote with `code` and [a link](https://example.org/).

## A heading with `code`

### A heading with [a link](more/other.md) and `code`

#### A fourth level with `code`

##### A fifth level with `code`

###### A sixth level with `code`

## Callouts

::: callout-note
A note with `code` and [a link with `code`](more/other.md).
:::

::: {.callout-tip title="A tip's title with `code`"}
A tip with `code` and [a link](more/other.md).
:::

::: callout-warning
## A warning's own heading

A warning with `code` and [a link](more/other.md), ==marked==.
:::

::: {.callout-important collapse="false"}
An open fold with `code` and [a link](more/other.md).
:::

::: {.callout-caution collapse="true"}
A closed fold with `code` and [a link](more/other.md).
:::

## A table with `code`

| Header with `code` | Header with [a link](more/other.md) |
|---|---|
| `code` in a cell | [a link with `code`](more/other.md) |
| ==a mark== | plain |

: A caption with `code`.

## A block quote with `code`

> A quotation with `code` and [a link with `code`](more/other.md).
>
> > And a nested one with [a link](more/other.md).

## Lists

- An item with `code` and [a link](more/other.md)
  1. A numbered one with `code`

Term with `code`
:   A definition with [a link](more/other.md).

::: column-margin
A margin note with `code` and [a link](more/other.md).
:::

## A tabset

::: panel-tabset
### A tab with `code`

Its panel, with [a link](more/other.md) and `code`.

### Another tab

```python
print("a tab's code")
```
:::

## Listings

The posts as a table here, and as a list after the content:

::: {#a-table}
:::

A listing by the site's template (a map of readings), its posts and an
item of a YAML file:

::: {#a-map}
:::

## An equation with `code`

$$ e^{i\pi} + 1 = 0 $$ {#eq-euler}

@eq-euler and ([-@eq-euler]), as Quarto's references.

## Included

::: {include="parts/included.md"}
:::

## A diagram

```mermaid
flowchart LR
  a["A box with text"] --> b["Another"]
```

## A gallery

A folder's pictures, each linking to itself (a lightbox with script):

::: {gallery=/img/gallery}
:::

## Code

```python
# a comment
import os

@decorator
def f(x: int = 0x1F, y="text\n") -> bool:
    """A docstring."""
    return x > 1.5 and os.path.exists(y)  # TODO: an alert
```

A block too wide for the page, which scrolls sideways (and so can be focused):

```
some-command --with-a-long-option=value --and-another-one=value --and-a-third-option=value --and-yet-another-option=value --until-the-line-is-far-too-wide-for-any-page
```

```{=html}
<p>Every token class pandoc's highlighter writes, each on the block's background:</p>
<div class="sourceCode"><pre class="sourceCode"><code class="sourceCode"><span class="al">al</span> <span class="an">an</span> <span class="at">at</span> <span class="bn">bn</span> <span class="bu">bu</span> <span class="cf">cf</span> <span class="ch">ch</span> <span class="cn">cn</span> <span class="co">co</span> <span class="cv">cv</span>
<span class="do">do</span> <span class="dt">dt</span> <span class="dv">dv</span> <span class="er">er</span> <span class="ex">ex</span> <span class="fl">fl</span> <span class="fu">fu</span> <span class="im">im</span> <span class="in">in</span> <span class="kw">kw</span>
<span class="op">op</span> <span class="ot">ot</span> <span class="pp">pp</span> <span class="sc">sc</span> <span class="ss">ss</span> <span class="st">st</span> <span class="va">va</span> <span class="vs">vs</span> <span class="wa">wa</span> plain</code></pre></div>
```

    An indented block: plain code.
