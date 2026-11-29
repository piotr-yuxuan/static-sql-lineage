create or replace view v1 as (select k from s) union all (select k from u);
create or replace transient table t2 cluster by (k) copy grants as select k from s;
create or replace view v3 with tag (t1 = 'x') as with tag as (select k from s) select k from tag;
