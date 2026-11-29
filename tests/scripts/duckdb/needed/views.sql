create table s (a int);
create table r (a int);
create view v1 as select a from s;
create view v2 as select a from v1;
create view w as select a from r;
create view x as select v2.a from v2 join w on w.a = v2.a;
create view y as select a from s;
