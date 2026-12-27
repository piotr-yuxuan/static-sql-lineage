INSERT INTO dbo.t (x) SELECT a FROM dbo.s IF (@a = 1)
INSERT INTO dbo.v (x) SELECT a FROM dbo.u
GO
INSERT INTO dbo.w (x) SELECT a FROM dbo.s IF (@b = 1
