CREATE VIEW dbo.vHint AS SELECT a /*+ note */, a + /*+ x */ 1 AS b FROM dbo.s
GO
CREATE VIEW dbo.vStar AS SELECT
-- all
s.* FROM dbo.s AS s
