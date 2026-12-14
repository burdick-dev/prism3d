# Keep one line per ELF when perf repeatedly fails to read the first addr2line result.
/^addr2line .*: could not read first record$/ {
    if (!($0 in count)) warnings[++entries] = $0
    count[$0]++
    next
}
{ print }
END {
    for (i = 1; i <= entries; i++) {
        line = warnings[i]
        if (count[line] == 1) print line
        else printf "%s (%d occurrences)\n", line, count[line]
    }
}
