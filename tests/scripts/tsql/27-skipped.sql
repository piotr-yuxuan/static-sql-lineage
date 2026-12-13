SET NOCOUNT ON
GO
CREATE TABLE dbo.Entity (Id int, Name nvarchar(10))
GO
CREATE UNIQUE NONCLUSTERED INDEX ix_entity_name ON dbo.Entity (Name)
GO
CREATE OR ALTER PROCEDURE dbo.LoadFact AS SELECT Id FROM dbo.Entity
GO
[dbo].[LoadFact]
GO
dbo.LoadFact
GO
IF NOT EXISTS (SELECT 1) EXEC dbo.sp_executesql @statement = N'ALTER TABLE dbo.Entity ADD Note int'
GO
PRINT 'loaded'
GO
SELECT Id FROM dbo.Entity
GO
WITH e AS (SELECT Id FROM dbo.Entity) SELECT Id FROM e
GO
DROP TABLE dbo.Entity
GO
