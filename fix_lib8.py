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

brace_count = 0
in_string = False
in_comment = False
escape = False
end_pos = -1

for i in range(idx, len(content)):
    char = content[i]
    if not in_string and not in_comment:
        if char == '{':
            brace_count += 1
        elif char == '}':
            brace_count -= 1
            if brace_count == 0:
                end_pos = i + 1
                print(f"Found end of test module at position {end_pos}")
                break
        elif char == '"':
            in_string = True
        elif char == '/' and i + 1 < len(content) and content[i+1] == '/':
            in_comment = True
        elif char == '"':
            in_string = True
            escape = False
        elif char == '\\' and not escape:
            escape = True
        elif char == '"' and not escape:
            in_string = False
            escape = False
        elif in_comment:
            if char == '\n':
                in_comment = False
        elif char == '/' and i + 1 < len(content) and content[i+1] == '/':
            in_comment = True
        elif char == '"':
            in_string = True
            escape = False
        escape = False
    else:
        # Skip this match, continue searching
        pass

    if end_pos != -1:
        break

if end_pos != -1:
    print(f"Found end of test module at position {end_pos}")
    # Save the cleaned content
    new_content = content[:end_pos]
    with open('rgaa-rs/crates/rgaa-skill-evaluator/src/lib.rs', 'w') as f:
        f.write(new_content)
    print("Done!")
else:
    print("No test module found")

EOF