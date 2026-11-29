# HTML tables in the shapes of real documents

Each part below is one shape of an HTML table, in words of our own. A table
that is well formed is drawn as a Markdown table is; one that has something
kiri does not read yet is shown as written.

<table>
  <thead>
    <tr><th>Name</th><th>Kind</th></tr>
  </thead>
  <tbody>
    <tr><td>Fern</td><td>plant</td></tr>
    <tr><td>Crab</td><td>animal</td></tr>
  </tbody>
</table>

A table whose cells and rows have no end tags:

<table>
  <tr><th>Name<th>Count
  <tr><td>Fern<td>12
  <tr><td>Moss<td>30
</table>

A layout grid with no header row, a picture and a name in each cell:

<table>
  <tr>
    <td align="center" width="50%"><img src="images/jiggy.gif" width="64"><br><sub>Jiggy</sub></td>
    <td align="center" width="50%"><img src="images/pattern.png" width="64"><br><sub>Pattern</sub></td>
  </tr>
</table>

Rows of different lengths, an empty row, a header in the first row only, and a
footer written before the body:

<table>
  <tr><th>One</th><th>Two</th></tr>
  <tr></tr>
  <tr><td>a</td></tr>
  <tfoot><tr><td>footer</td></tr></tfoot>
  <tr><td>b</td><td>c</td><td>d</td></tr>
</table>

Cells with paragraphs in them, and a break:

<table>
  <tr>
    <td><p>First paragraph.</p><p>Second paragraph.</p></td>
    <td>Text<br>after a break</td>
  </tr>
</table>

A table with a Markdown block in a cell between blank lines:

<table>
<tr><td>

**Bold** from Markdown

</td><td>plain</td></tr>
</table>

A caption is a paragraph above its table:

<table>
  <caption>A caption</caption>
  <tr><td>a</td></tr>
</table>

Not read yet, so shown as written: a `colspan`, a `rowspan`, a table in a
cell, a `<pre>` in a cell and a text between the rows.

<table>
  <tr><td colspan="2">Wide cell</td></tr>
  <tr><td>a</td><td>b</td></tr>
</table>

<table>
  <tr><td rowspan="2">Tall cell</td><td>a</td></tr>
  <tr><td>b</td></tr>
</table>

<table>
  <tr><td><table><tr><td>inner</td></tr></table></td></tr>
</table>

<table>
  <tr><td><pre>code</pre></td></tr>
</table>

<table>
  <tr><td>a</td></tr>
  between the rows
</table>

A table with a list and a heading in its cells:

<table>
  <tr>
    <td><ul><li>one</li><li>two</li></ul></td>
    <td><h3>Heading</h3>and a paragraph</td>
  </tr>
</table>

Broken ones: a table never ended, and a cell outside a table.

<table>
  <tr><td>never ended</td></tr>

<div><td>stray cell</td></div>
