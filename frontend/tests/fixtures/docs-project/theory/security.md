# Markdown Safety

Raw HTML must not become executable markup. The following lines should be shown
as text:

<script>alert("script")</script>

<img src="x" onerror="alert('image')">

<iframe src="https://example.com"></iframe>

A JavaScript link: [click me](javascript:alert("link")).

A data link: [data](data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==).

A KaTeX link with a dangerous target: $\href{javascript:alert("katex")}{x}$.

A safe external link: [example](https://example.com).
