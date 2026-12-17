-- seed.sql 用显式 id 插入数据，IDENTITY 序列不会自动前进。
-- 仅在 initdb 首次初始化时执行，使注册 / 新建支出等操作开箱可用。
SELECT setval('users_id_seq', (SELECT max(id) FROM users));
SELECT setval('travels_id_seq', (SELECT max(id) FROM travels));
SELECT setval('travel_members_id_seq', (SELECT max(id) FROM travel_members));
SELECT setval('expenses_id_seq', (SELECT max(id) FROM expenses));
SELECT setval('expense_shares_id_seq', (SELECT max(id) FROM expense_shares));
