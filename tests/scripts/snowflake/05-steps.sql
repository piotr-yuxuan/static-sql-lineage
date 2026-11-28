create table s (id int, flag int);
create view t as
with a as (select id, flag from s),
     b as (select id from a where flag)
select id from b;
create table u (id int);
create view w as select id from s union all select id from u;
