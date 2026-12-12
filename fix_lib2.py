#!/usr/bin/env python3
with open('rgaa-rs/crates/rgaa-skill-evaluator/src/lib.rs', 'r') as f:
    content = f.read()

# Find the first occurrence of the test module
idx = content.find('#[cfg(test)]')
if idx == -1:
    print("Test module not found")
    exit(1)

# Find the mod tests { line
start = content.find('mod tests {', content.find('#[cfg(test)]'))
if start == -1:
    print("mod tests not found")
    exit(1)

# Find the matching closing brace
brace_count = 0
in_string = False
in_comment = False
escape = False
end_pos = -1

for i in range(idx, len(content)):
    char = content[i]
    if not in_string and not in_comment:
        if content[i] == '{':
            brace_count += 1
        elif content[i] == '}':
            brace_count -= 1
            if brace_count == 0:
                end_pos = i + 1
                print(f"Found end of test module at position {end_pos}")
                break
        elif content[i] == '"':
            in_string = True
        elif content[i] == '/' and i + 1 < len(content) and content[i+1] == '/':
            in_comment = True
        elif content[i] == '"':
            in_string = True
            escape = False
        elif content[i] == '\\' and not escape:
            escape = True
        elif content[i] == '"' and not escape:
            in_string = False
            escape = False
        elif in_comment:
            if content[i] == '\n':
                in_comment = False
        elif content[i] == '/' and i + 1 < len(content) and content[i+1] == '/':
            in_comment = True
        elif content[i] == '"':
            in_string = True
            escape = False
        escape = False
    else:
        print("No test module found")

print(f"Found end at position {end_pos}")

EOF