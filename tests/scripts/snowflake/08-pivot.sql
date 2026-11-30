create table sales (region varchar, quarter varchar, amount number);
create table wide (id int, a int, b int);
create view w as select region, "'Q1'" as q1 from v;
create view v as select * from sales pivot (sum(amount) for quarter in ('Q1', 'Q2')) as p;
create view x as select id, metric, val from wide unpivot (val for metric in (a, b));
create view y as select * from (select amount, quarter as qa, quarter as qd, region from z) pivot (sum(amount) for qa in ('Q1')) pivot (count(region) for qd in ('Q1'));
create view z as select region, quarter, amount from sales;
create view u as select region, n, m from sales pivot (sum(amount) for quarter in ('Q1')) as p unpivot (m for n in ("'Q1'")) as q;
create view r as select region from (z join wide on z.region = wide.id) pivot (sum(amount) for quarter in ('Q1')) as p;
