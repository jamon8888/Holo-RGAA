#!/usr/bin/env python3
with open('rgaa-rs/crates/rgaa-skill-evaluator/src/lib.rs', 'r') as f:
    content = f.read()

# Find the test module
idx = content.find('mod tests')
if idx != -1:
    print(f'Found mod tests at position {idx}')
    print(repr(content[idx:idx+200]))
else:
    print('mod tests not found')
    
    # Search for any test-related content
    for term in ['mod tests', '#[cfg(test)]', '#[test]', 'fn test_']:
        idx = content.find(term)
        if idx != -1:
            print(f'Found {term} at position {idx}')
            print(repr(content[idx:idx+100]))
        else:
            print(f'{term} not found')
    
    # Check the end of the file
    print(f'Total length: {len(content)}')
    print(f'Last 500 chars: {repr(content[-500:])}')

EOF