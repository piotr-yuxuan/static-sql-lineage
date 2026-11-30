create table t (a int);
create table s (x int);
update t set nope = s.x from s;
