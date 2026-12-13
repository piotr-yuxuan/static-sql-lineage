create table s (a int);
create or replace function f() returns int as '1';
alter table s add column b int;
grant select on table s to role r;
select a from s;
(select a from s) union (select a from s);
with c as (select a from s) select a from c;
drop table s;
