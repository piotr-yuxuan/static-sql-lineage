INSERT INTO dbo.Fact (Id, Amount) SELECT Id, Amount FROM dbo.Stage
INSERT INTO dbo.Fact (Id, Amount) SELECT Id, Amount * 2 FROM dbo.Stage
INSERT INTO dbo.Fact (Id, Amount) SELECT Id, Amount FROM dbo.Stage2
INSERT INTO dbo.Fact (Id) SELECT Id, Amount FROM dbo.Stage
