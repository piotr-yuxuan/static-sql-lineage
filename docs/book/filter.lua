-- SPDX-License-Identifier: EUPL-1.2
-- What the book changes in the pages, which are written for GitHub: where a link leads, and the widths of a table.

local site = "https://github.com/piotr-yuxuan/static-sql-lineage/"

-- A link to a page of the book, whose copy ends in `.qmd`, is one that Quarto follows; README.md is its index. A link to
-- any other file of the repository leads to GitHub.
function Link(link)
  if link.target:match("^%a+:") or link.target:sub(1, 1) == "#" then return nil end
  local path, anchor = link.target:match("^([^#]*)(.*)$")
  local root = quarto.project.directory
  local from = pandoc.path.directory(pandoc.path.make_relative(quarto.doc.input_file, root))
  -- The path from the root, each `..` taking the folder before it away.
  local parts = pandoc.List()
  for _, part in ipairs(pandoc.path.split(pandoc.path.join({ from, path }))) do
    if part == ".." then parts:remove() elseif part ~= "." then parts:insert(part) end
  end
  local file = table.concat(parts, "/")
  local page = file == "README.md" and "index.qmd" or file:gsub("%.md$", ".qmd")
  local input = page ~= file and io.open(root .. "/" .. page)
  if input then
    input:close()
    link.target = (from == "." and page or pandoc.path.make_relative(page, from, true)) .. anchor
    return link
  end
  link.target = site .. (path:match("/$") and "tree" or "blob") .. "/main/" .. file .. anchor
  return link
end

-- Each column takes the room that its content needs, rather than that of its dashes.
function Table(element)
  for _, column in ipairs(element.colspecs) do column[2] = nil end
  return element
end
