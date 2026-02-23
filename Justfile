setup:
  docker compose up -d postgres
  psql -f test_data/populate_test_schema.sql
