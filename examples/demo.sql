CREATE TABLE students (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  gpa REAL,
  active BOOLEAN NOT NULL,
  year INTEGER
);
INSERT INTO students (id, name, gpa, active, year)
  VALUES (1, 'Amara', 3.85, TRUE, 2026);
INSERT INTO students (id, name, gpa, active, year)
  VALUES (2, 'Bjorn', 3.1, TRUE, 2025);
INSERT INTO students (id, name, active, year)
  VALUES (3, 'Chidi', FALSE, 2026);
SELECT name, gpa FROM students
  WHERE active = TRUE ORDER BY gpa DESC;
SELECT COUNT(*) FROM students;
BEGIN;
UPDATE students SET year = 2030 WHERE id = 1;
ROLLBACK;
CREATE INDEX by_year ON students (year);
EXPLAIN SELECT name FROM students
  WHERE year = 2026 AND active = TRUE;
