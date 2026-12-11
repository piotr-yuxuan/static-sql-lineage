create table t (a int);
insert into t select a from t;
create or replace table T as select a from s;
