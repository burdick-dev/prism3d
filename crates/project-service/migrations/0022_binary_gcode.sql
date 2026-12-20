alter table project_artifacts
    drop constraint project_artifacts_kind_check,
    add check (kind in ('gcode', 'bgcode', 'sliced_3mf'));
