-- What a program needs to decide whether two sources' figures can be compared (ticket #07).
-- Two figures are comparable only when they report the same measure, in the same unit, with the
-- same price meaning, for the same property scope, geography and period, with the period dated
-- the same way. Free text is not enough to decide that, so each metric carries codes.
ALTER TABLE metrics ADD COLUMN measure TEXT;
ALTER TABLE metrics ADD COLUMN scope_code TEXT NOT NULL DEFAULT '';
ALTER TABLE metrics ADD COLUMN period_basis TEXT NOT NULL DEFAULT '';

UPDATE metrics
SET measure = 'sales_volume',
    period_basis = 'registration_month',
    scope_code = CASE key
        WHEN 'ptt.res_1fam'      THEN 'single_family_any_lot'
        WHEN 'ptt.res_acreage'   THEN 'acreage_any_lot'
        WHEN 'ptt.res_total'     THEN 'all_residential'
        WHEN 'ptt.res_unknown'   THEN 'residential_unknown_type'
        WHEN 'ptt.unknown_class' THEN 'no_property_class'
        WHEN 'ptt.all_classes'   THEN 'all_property_types'
        ELSE ''
    END
WHERE source_id = 'bc-ptt';
