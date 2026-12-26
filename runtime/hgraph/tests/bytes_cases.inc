R"cases(
# Shared Rust/C++ operands (COLL-1, TYPE-1, TYPE-24, OPS-1 to OPS-3, OPS-6 to OPS-8, OPS-12, OPS-16).
# Each line ends with the expected value or HGL error code.
# Text operands and octets are hex, with "-" for empty. Scalar conversions
# to text give plain text; f64 operands are their binary64 bits in hex.
# Integer byte orders are b(ig) or l(ittle), followed by s(igned) or u(unsigned).
# Hand-picked edges
str_add - - -
str_cmp - - equivalent
str_add - 00 00
str_cmp - 00 less
str_add 0041 00 004100
str_cmp 0041 00 greater
str_add 41 61 4161
str_cmp 41 61 less
str_add 7a c3a9 7ac3a9
str_cmp 7a c3a9 less
str_add c3a9 65cc81 c3a965cc81
str_cmp c3a9 65cc81 greater
str_add e282ac f09f9880 e282acf09f9880
str_cmp e282ac f09f9880 less
str_add f48fbfbf efbfbf f48fbfbfefbfbf
str_cmp f48fbfbf efbfbf greater
bytes_add - - -
bytes_cmp - - equivalent
bytes_add 61 6100 616100
bytes_cmp 61 6100 less
bytes_add 80 7f 807f
bytes_cmp 80 7f greater
bytes_add 00ff 00 00ff00
bytes_cmp 00ff 00 greater
bytes_add c3 a9 c3a9
bytes_cmp c3 a9 greater
bytes_add ff ff ffff
bytes_cmp ff ff equivalent
str_len - 0
bytes_len - 0
encode - -
decode_error - -
decode_fail - -
str_len 61c3a9e282acf09f9880 4
bytes_len 61c3a9e282acf09f9880 10
encode 61c3a9e282acf09f9880 61c3a9e282acf09f9880
decode_error 61c3a9e282acf09f9880 61c3a9e282acf09f9880
decode_fail 61c3a9e282acf09f9880 61c3a9e282acf09f9880
str_len 65cc8100 3
bytes_len 65cc8100 4
encode 65cc8100 65cc8100
decode_error 65cc8100 65cc8100
decode_fail 65cc8100 65cc8100
str_len efbbbfed9fbfee8080f48fbfbf 4
bytes_len efbbbfed9fbfee8080f48fbfbf 13
encode efbbbfed9fbfee8080f48fbfbf efbbbfed9fbfee8080f48fbfbf
decode_error efbbbfed9fbfee8080f48fbfbf efbbbfed9fbfee8080f48fbfbf
decode_fail efbbbfed9fbfee8080f48fbfbf efbbbfed9fbfee8080f48fbfbf
decode_error 80 convert.invalid
decode_fail 80 convert.invalid
decode_error c080 convert.invalid
decode_fail c080 convert.invalid
decode_error c2 convert.invalid
decode_fail c2 convert.invalid
decode_error e228a1 convert.invalid
decode_fail e228a1 convert.invalid
decode_error e08080 convert.invalid
decode_fail e08080 convert.invalid
decode_error eda080 convert.invalid
decode_fail eda080 convert.invalid
decode_error f0808080 convert.invalid
decode_fail f0808080 convert.invalid
decode_error f4908080 convert.invalid
decode_fail f4908080 convert.invalid
decode_error f5808080 convert.invalid
decode_fail f5808080 convert.invalid
decode_error ff convert.invalid
decode_fail ff convert.invalid
decode_error 61e282 convert.invalid
decode_fail 61e282 convert.invalid
str_mul - 9223372036854775807 -
str_mul - -9223372036854775808 numeric.out_of_range
str_mul 6162 -1 numeric.out_of_range
str_mul 616263 0 -
str_mul 6100 1 6100
str_mul c3a9f09f9880 3 c3a9f09f9880c3a9f09f9880c3a9f09f9880
i64_str -9223372036854775808 -9223372036854775808
i64_str 9223372036854775807 9223372036854775807
i64_str 0 0
i64_str -1 -1
f64_str 0000000000000000 0.0
f64_str 8000000000000000 -0.0
f64_str 0000000000000001 5e-324
f64_str 0010000000000000 2.2250738585072014e-308
f64_str 7fefffffffffffff 1.7976931348623157e308
f64_str 7ff0000000000000 inf
f64_str fff0000000000000 -inf
f64_str 7ff8000000000000 nan
f64_str fff8000000000000 nan
f64_str 3f1a36e2eb1c432d 0.0001
f64_str 3f1a36e2eb1c432c 9.999999999999999e-5
f64_str 4341c37937e08000 1e16
f64_str 4341c37937e07fff 9999999999999998.0
f64_str 41d2e08089624000 1266811429.5351562
bool_str true true
bool_str false false
contiguous - -
contiguous 00ff0080 00ff0080
int_in_bytes - bu convert.invalid
int_in_bytes 000000000000000000 bu convert.invalid
int_in_bytes ff bu 255
int_in_bytes 012345 bu 74565
int_in_bytes 8000000000000000 bu convert.invalid
int_in_bytes ffffffffffffffff bu convert.invalid
int_in_bytes - lu convert.invalid
int_in_bytes 000000000000000000 lu convert.invalid
int_in_bytes ff lu 255
int_in_bytes 012345 lu 4530945
int_in_bytes 8000000000000000 lu 128
int_in_bytes ffffffffffffffff lu convert.invalid
int_in_bytes - bs convert.invalid
int_in_bytes 000000000000000000 bs convert.invalid
int_in_bytes ff bs -1
int_in_bytes 012345 bs 74565
int_in_bytes 8000000000000000 bs -9223372036854775808
int_in_bytes ffffffffffffffff bs -1
int_in_bytes - ls convert.invalid
int_in_bytes 000000000000000000 ls convert.invalid
int_in_bytes ff ls -1
int_in_bytes 012345 ls 4530945
int_in_bytes 8000000000000000 ls 128
int_in_bytes ffffffffffffffff ls -1
bytes_of_int 0 0 bu convert.invalid
bytes_of_int 0 -1 ls convert.invalid
bytes_of_int 0 9 bu convert.invalid
bytes_of_int 0 -9223372036854775808 lu convert.invalid
bytes_of_int 0 9223372036854775807 bs convert.invalid
bytes_of_int -1 8 bu convert.invalid
bytes_of_int -128 1 bs 80
bytes_of_int -129 1 ls convert.invalid
bytes_of_int 127 1 bs 7f
bytes_of_int 128 1 ls convert.invalid
bytes_of_int 255 1 bu ff
bytes_of_int 256 1 lu convert.invalid
bytes_of_int -9223372036854775808 8 bs 8000000000000000
bytes_of_int -9223372036854775808 8 ls 0000000000000080
bytes_of_int 9223372036854775807 8 bu 7fffffffffffffff
bytes_of_int 9223372036854775807 8 lu ffffffffffffff7f

# Generated operands, Python random.Random(3279). Expected values from Python's
# Unicode order, strict UTF-8, int.from_bytes, int.to_bytes and float repr.
str_add 69ceba 69cebade92 69ceba69cebade92
str_cmp 69ceba 69cebade92 less
bytes_add 3b 0f 3b0f
bytes_cmp 3b 0f greater
encode 69ceba 69ceba
decode_error 69ceba 69ceba
decode_fail 69ceba 69ceba
str_len 69ceba 2
bytes_len 3b 1
contiguous 3b 3b
str_mul 69cebade92 4 69cebade9269cebade9269cebade9269cebade92
i64_str 6426495756597076049 6426495756597076049
f64_str 0833a9e76db75c77 3.722106970821967e-269
str_add c4b2eaaa82e3bfbdc3ab c4b2eaaa82e3bfbdc3abf2abb7a2 c4b2eaaa82e3bfbdc3abc4b2eaaa82e3bfbdc3abf2abb7a2
str_cmp c4b2eaaa82e3bfbdc3ab c4b2eaaa82e3bfbdc3abf2abb7a2 less
bytes_add 4d34576b9b6bc2243e25f08a 4d34576b9b6bc2243e25f0f1 4d34576b9b6bc2243e25f08a4d34576b9b6bc2243e25f0f1
bytes_cmp 4d34576b9b6bc2243e25f08a 4d34576b9b6bc2243e25f0f1 less
encode c4b2eaaa82e3bfbdc3ab c4b2eaaa82e3bfbdc3ab
decode_error c4b2eaaa82e3bfbdc3ab c4b2eaaa82e3bfbdc3ab
decode_fail c4b2eaaa82e3bfbdc3ab c4b2eaaa82e3bfbdc3ab
str_len c4b2eaaa82e3bfbdc3ab 4
bytes_len 4d34576b9b6bc2243e25f08a 12
contiguous 4d34576b9b6bc2243e25f08a 4d34576b9b6bc2243e25f08a
str_mul c4b2eaaa82e3bfbdc3abf2abb7a2 2 c4b2eaaa82e3bfbdc3abf2abb7a2c4b2eaaa82e3bfbdc3abf2abb7a2
i64_str -7849650885913388456 -7849650885913388456
f64_str f11efb5574554960 -7.880665107481149e236
str_add e68dabe69d9c c7ad e68dabe69d9cc7ad
str_cmp e68dabe69d9c c7ad greater
bytes_add 24398847ee5ccc9cb295 24398847ee5ccc9cb229 24398847ee5ccc9cb29524398847ee5ccc9cb229
bytes_cmp 24398847ee5ccc9cb295 24398847ee5ccc9cb229 greater
encode e68dabe69d9c e68dabe69d9c
decode_error e68dabe69d9c e68dabe69d9c
decode_fail e68dabe69d9c e68dabe69d9c
str_len e68dabe69d9c 2
bytes_len 24398847ee5ccc9cb295 10
contiguous 24398847ee5ccc9cb295 24398847ee5ccc9cb295
str_mul c7ad 0 -
i64_str 2349684158262475518 2349684158262475518
f64_str 8d2128bb448db17b -1.963307099650604e-245
str_add cd82dcbaf19ab8b4 cd82dcbaf19ab8b4cfbf cd82dcbaf19ab8b4cd82dcbaf19ab8b4cfbf
str_cmp cd82dcbaf19ab8b4 cd82dcbaf19ab8b4cfbf less
bytes_add 09b1e5f03d 09b1e5f06e 09b1e5f03d09b1e5f06e
bytes_cmp 09b1e5f03d 09b1e5f06e less
encode cd82dcbaf19ab8b4 cd82dcbaf19ab8b4
decode_error cd82dcbaf19ab8b4 cd82dcbaf19ab8b4
decode_fail cd82dcbaf19ab8b4 cd82dcbaf19ab8b4
str_len cd82dcbaf19ab8b4 3
bytes_len 09b1e5f03d 5
contiguous 09b1e5f03d 09b1e5f03d
str_mul cd82dcbaf19ab8b4cfbf 4 cd82dcbaf19ab8b4cfbfcd82dcbaf19ab8b4cfbfcd82dcbaf19ab8b4cfbfcd82dcbaf19ab8b4cfbf
i64_str 8512630791661447360 8512630791661447360
f64_str 21db502739ea3397 1.3670773218387282e-145
str_add cbb9f482b9a9d28530 cbb9f482b9a9d285301e cbb9f482b9a9d28530cbb9f482b9a9d285301e
str_cmp cbb9f482b9a9d28530 cbb9f482b9a9d285301e less
bytes_add e835213ee7fb411abed65e e835213ee7fb411abed650 e835213ee7fb411abed65ee835213ee7fb411abed650
bytes_cmp e835213ee7fb411abed65e e835213ee7fb411abed650 greater
encode cbb9f482b9a9d28530 cbb9f482b9a9d28530
decode_error cbb9f482b9a9d28530 cbb9f482b9a9d28530
decode_fail cbb9f482b9a9d28530 cbb9f482b9a9d28530
str_len cbb9f482b9a9d28530 4
bytes_len e835213ee7fb411abed65e 11
contiguous e835213ee7fb411abed65e e835213ee7fb411abed65e
str_mul cbb9f482b9a9d285301e 4 cbb9f482b9a9d285301ecbb9f482b9a9d285301ecbb9f482b9a9d285301ecbb9f482b9a9d285301e
i64_str 7322874519870348781 7322874519870348781
f64_str 047a149907b772f0 4.281928323567677e-287
str_add e39dad 3f e39dad3f
str_cmp e39dad 3f greater
bytes_add 56dbf30db869ea 56dbf30db86974 56dbf30db869ea56dbf30db86974
bytes_cmp 56dbf30db869ea 56dbf30db86974 greater
encode e39dad e39dad
decode_error e39dad e39dad
decode_fail e39dad e39dad
str_len e39dad 1
bytes_len 56dbf30db869ea 7
contiguous 56dbf30db869ea 56dbf30db869ea
str_mul 3f 0 -
i64_str -8944485272519360372 -8944485272519360372
f64_str 5b0abfa04cabb81b 3.70824327303892e130
str_add 63f192b291d8a6 63f192b291d8a6f09482aa 63f192b291d8a663f192b291d8a6f09482aa
str_cmp 63f192b291d8a6 63f192b291d8a6f09482aa less
bytes_add 551f5acc1ad1d9d6 551f5acc1ad1d966 551f5acc1ad1d9d6551f5acc1ad1d966
bytes_cmp 551f5acc1ad1d9d6 551f5acc1ad1d966 greater
encode 63f192b291d8a6 63f192b291d8a6
decode_error 63f192b291d8a6 63f192b291d8a6
decode_fail 63f192b291d8a6 63f192b291d8a6
str_len 63f192b291d8a6 3
bytes_len 551f5acc1ad1d9d6 8
contiguous 551f5acc1ad1d9d6 551f5acc1ad1d9d6
str_mul 63f192b291d8a6f09482aa 4 63f192b291d8a6f09482aa63f192b291d8a6f09482aa63f192b291d8a6f09482aa63f192b291d8a6f09482aa
i64_str -4085299214434124927 -4085299214434124927
f64_str 5581ff72579cf6ae 8.062112818587587e103
str_add 45f19ba3b5d6a7f1a8bebaf19e88b3d2ae 45f2b28389 45f19ba3b5d6a7f1a8bebaf19e88b3d2ae45f2b28389
str_cmp 45f19ba3b5d6a7f1a8bebaf19e88b3d2ae 45f2b28389 less
bytes_add 2796ffea 2796ff9d 2796ffea2796ff9d
bytes_cmp 2796ffea 2796ff9d greater
encode 45f19ba3b5d6a7f1a8bebaf19e88b3d2ae 45f19ba3b5d6a7f1a8bebaf19e88b3d2ae
decode_error 45f19ba3b5d6a7f1a8bebaf19e88b3d2ae 45f19ba3b5d6a7f1a8bebaf19e88b3d2ae
decode_fail 45f19ba3b5d6a7f1a8bebaf19e88b3d2ae 45f19ba3b5d6a7f1a8bebaf19e88b3d2ae
str_len 45f19ba3b5d6a7f1a8bebaf19e88b3d2ae 6
bytes_len 2796ffea 4
contiguous 2796ffea 2796ffea
str_mul 45f2b28389 0 -
i64_str -1244115817633287560 -1244115817633287560
f64_str f69b1c3ce62c7204 -2.1341779039781486e263
bytes_of_int 114 1 bu 72
int_in_bytes 72 bu 114
bytes_of_int -1 1 bu convert.invalid
int_in_bytes 85 bu 133
bytes_of_int 78 1 lu 4e
int_in_bytes 4e lu 78
bytes_of_int 256 1 lu convert.invalid
int_in_bytes d1 lu 209
bytes_of_int -49 1 bs cf
int_in_bytes cf bs -49
bytes_of_int 128 1 bs convert.invalid
int_in_bytes da bs -38
bytes_of_int 70 1 ls 46
int_in_bytes 46 ls 70
bytes_of_int -129 1 ls convert.invalid
int_in_bytes 58 ls 88
bytes_of_int 31388 2 bu 7a9c
int_in_bytes 7a9c bu 31388
bytes_of_int -1 2 bu convert.invalid
int_in_bytes 7d4b bu 32075
bytes_of_int 7786 2 lu 6a1e
int_in_bytes 6a1e lu 7786
bytes_of_int 65536 2 lu convert.invalid
int_in_bytes 5c46 lu 18012
bytes_of_int -1897 2 bs f897
int_in_bytes f897 bs -1897
bytes_of_int -32769 2 bs convert.invalid
int_in_bytes 0e63 bs 3683
bytes_of_int 25684 2 ls 5464
int_in_bytes 5464 ls 25684
bytes_of_int 32768 2 ls convert.invalid
int_in_bytes 164e ls 19990
bytes_of_int 717271 3 bu 0af1d7
int_in_bytes 0af1d7 bu 717271
bytes_of_int 16777216 3 bu convert.invalid
int_in_bytes d34166 bu 13844838
bytes_of_int 8995691 3 lu 6b4389
int_in_bytes 6b4389 lu 8995691
bytes_of_int -1 3 lu convert.invalid
int_in_bytes c76c90 lu 9465031
bytes_of_int 5660130 3 bs 565de2
int_in_bytes 565de2 bs 5660130
bytes_of_int -8388609 3 bs convert.invalid
int_in_bytes 9fd643 bs -6302141
bytes_of_int -1584891 3 ls 05d1e7
int_in_bytes 05d1e7 ls -1584891
bytes_of_int 8388608 3 ls convert.invalid
int_in_bytes 853b04 ls 277381
bytes_of_int 1330193409 4 bu 4f492401
int_in_bytes 4f492401 bu 1330193409
bytes_of_int -1 4 bu convert.invalid
int_in_bytes c414c0cc bu 3289694412
bytes_of_int 3033757952 4 lu 0079d3b4
int_in_bytes 0079d3b4 lu 3033757952
bytes_of_int -1 4 lu convert.invalid
int_in_bytes f857d611 lu 299259896
bytes_of_int -1031677154 4 bs c281db1e
int_in_bytes c281db1e bs -1031677154
bytes_of_int -2147483649 4 bs convert.invalid
int_in_bytes 15ca92ab bs 365597355
bytes_of_int 1523315024 4 ls 50f1cb5a
int_in_bytes 50f1cb5a ls 1523315024
bytes_of_int -2147483649 4 ls convert.invalid
int_in_bytes 074d87b1 ls -1316532985
bytes_of_int 787855079168 5 bu b76fd27700
int_in_bytes b76fd27700 bu 787855079168
bytes_of_int 1099511627776 5 bu convert.invalid
int_in_bytes 300f887a59 bu 206419032665
bytes_of_int 1005524614194 5 lu 32fcef1dea
int_in_bytes 32fcef1dea lu 1005524614194
bytes_of_int 1099511627776 5 lu convert.invalid
int_in_bytes 323cd19edf lu 960442219570
bytes_of_int -358525284766 5 bs ac863a4e62
int_in_bytes ac863a4e62 bs -358525284766
bytes_of_int 549755813888 5 bs convert.invalid
int_in_bytes e9baca3f9c bs -95650431076
bytes_of_int -299929996598 5 ls ca72c72aba
int_in_bytes ca72c72aba ls -299929996598
bytes_of_int -549755813889 5 ls convert.invalid
int_in_bytes 248253ec32 ls 218713260580
bytes_of_int 67372466191589 6 bu 3d465fea3ce5
int_in_bytes 3d465fea3ce5 bu 67372466191589
bytes_of_int -1 6 bu convert.invalid
int_in_bytes 6f7d40f0439f bu 122583751082911
bytes_of_int 216970262548058 6 lu 5a0e6d5355c5
int_in_bytes 5a0e6d5355c5 lu 216970262548058
bytes_of_int -1 6 lu convert.invalid
int_in_bytes 9c0d6211f936 lu 60443366395292
bytes_of_int -90952605280890 6 bs ad4772455586
int_in_bytes ad4772455586 bs -90952605280890
bytes_of_int -140737488355329 6 bs convert.invalid
int_in_bytes 6c7af058bbe9 bs 119275274157033
bytes_of_int 42140938636071 6 ls 278badb35326
int_in_bytes 278badb35326 ls 42140938636071
bytes_of_int -140737488355329 6 ls convert.invalid
int_in_bytes 0d567bcb9bfc ls -3728912722419
bytes_of_int 28960684793166179 7 bu 66e396e18c7963
int_in_bytes 66e396e18c7963 bu 28960684793166179
bytes_of_int 72057594037927936 7 bu convert.invalid
int_in_bytes f991bfc7b6f415 bu 70247522076390421
bytes_of_int 31320735095854730 7 lu 8a167ee90a466f
int_in_bytes 8a167ee90a466f lu 31320735095854730
bytes_of_int -1 7 lu convert.invalid
int_in_bytes 2f93cfe5139a16 lu 6361859738276655
bytes_of_int -17462477622795626 7 bs c1f5f818652296
int_in_bytes c1f5f818652296 bs -17462477622795626
bytes_of_int 36028797018963968 7 bs convert.invalid
int_in_bytes ffa7d1c9780b02 bs -96955506619646
bytes_of_int -4888119683666717 7 ls e3aca2f247a2ee
int_in_bytes e3aca2f247a2ee ls -4888119683666717
bytes_of_int 36028797018963968 7 ls convert.invalid
int_in_bytes 1e9c3bc82a9deb ls -5738167437386722
bytes_of_int 1516516590402109223 8 bu 150bbfcddae77f27
int_in_bytes 150bbfcddae77f27 bu 1516516590402109223
int_in_bytes 2eb8c3ff335837de bu 3366656222304942046
bytes_of_int 4715702239630079017 8 lu 2934aabb338a7141
int_in_bytes 2934aabb338a7141 lu 4715702239630079017
int_in_bytes 5f85aeacc9f89633 lu 3717432087510156639
bytes_of_int 6660064749362221783 8 bs 5c6d4d9a5ed612d7
int_in_bytes 5c6d4d9a5ed612d7 bs 6660064749362221783
int_in_bytes 6f610f5fcdfb529c bs 8025712915103044252
bytes_of_int 8497693426636479257 8 ls 19dbd61826dfed75
int_in_bytes 19dbd61826dfed75 ls 8497693426636479257
int_in_bytes 049684921f170df4 ls -861006529388308988
)cases"
