create table s (id int, flag int);
create view t as
with a as (select id, flag from s),
     b as (select id from a where flag)
select id from b;
