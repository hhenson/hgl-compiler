R"cases(
# TYPE-1, OPS-2, OPS-3, NUM-5, NUM-6, OPS-6, FMT-5.
# type;left;right;equal;comparison;left text;right text
# f64 as hexadecimal bits, dates as epoch days, times as microseconds.
i64;-9223372036854775808;9223372036854775807;false;less;-9223372036854775808;9223372036854775807
i64;-1;-1;true;equivalent;-1;-1
i64;9007199254740993;9007199254740992;false;greater;9007199254740993;9007199254740992
f64;8000000000000000;0000000000000000;true;equivalent;-0.0;0.0
f64;7ff8000000000001;7ff8000000000001;false;unordered;nan;nan
f64;fff8000000000001;3ff0000000000000;false;unordered;nan;1.0
f64;fff0000000000000;7ff0000000000000;false;less;-inf;inf
f64;3ff0000000000000;0000000000000001;false;greater;1.0;5e-324
bool;false;true;false;less;false;true
bool;true;true;true;equivalent;true;true
str;;a;false;less;;a
str;B;a;false;less;B;a
str;é;é;false;greater;é;é
str;€;😀;false;less;€;😀
str;1234567890123456789012;12345678901234567890123;false;less;1234567890123456789012;12345678901234567890123
str;12345678901234567890123;12345678901234567890123;true;equivalent;12345678901234567890123;12345678901234567890123
date;-719162;2932896;false;less;0001-01-01;9999-12-31
date;0;0;true;equivalent;1970-01-01;1970-01-01
time;86399999999;0;false;greater;23:59:59.999999;00:00:00
time;1;1;true;equivalent;00:00:00.000001;00:00:00.000001
datetime;-1;0;false;less;1969-12-31T23:59:59.999999Z;1970-01-01T00:00:00Z
datetime;1000000;1000000;true;equivalent;1970-01-01T00:00:01Z;1970-01-01T00:00:01Z
duration;-300000000;0;false;less;-5m;0s
duration;1500000;1500000;true;equivalent;1s500ms;1s500ms
# OPS-2: proposed direction. Engine literal for civil time, outside FMT-5.
civil_datetime;-1;0;false;less;@1969-12-31T23:59:59.999999;@1970-01-01T00:00
civil_datetime;1795339800250000;1795339800250000;true;equivalent;@2026-11-22T09:30:00.25;@2026-11-22T09:30:00.25
)cases"
