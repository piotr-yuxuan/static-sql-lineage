create table s (a int);
create view t as select a, nope from s;
create view r as select a + 1 from s;
