create table s (a int);
create table t (a int);
insert into t (a) with c as (select a from t) select a from c;
insert into t (a) select a from s;
