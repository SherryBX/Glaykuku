import { render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { HighlightedText } from './HighlightedText';

describe('HighlightedText', () => {
  it('renders plain text when matchIndices is omitted or empty', () => {
    const { container } = render(<HighlightedText text="Visual Studio Code" />);
    expect(container.textContent).toBe('Visual Studio Code');
    expect(container.querySelectorAll('mark')).toHaveLength(0);
  });

  it('merges contiguous matched indices and preserves exact textContent for ASCII and CJK', () => {
    const { container } = render(
      <HighlightedText text="Visual Studio Code" matchIndices={[0, 1, 2, 7, 14]} />,
    );
    expect(container.textContent).toBe('Visual Studio Code');
    const marks = Array.from(container.querySelectorAll('mark')).map((el) => el.textContent);
    expect(marks).toEqual(['Vis', 'S', 'C']);

    const cjk = render(<HighlightedText text="蓝牙和设备" matchIndices={[0, 1]} />);
    expect(cjk.container.textContent).toBe('蓝牙和设备');
    expect(Array.from(cjk.container.querySelectorAll('mark')).map((el) => el.textContent)).toEqual([
      '蓝牙',
    ]);
  });

  it('ignores out-of-range indices safely', () => {
    const { container } = render(<HighlightedText text="Calc" matchIndices={[-1, 99]} />);
    expect(container.textContent).toBe('Calc');
    expect(container.querySelectorAll('mark')).toHaveLength(0);
  });
});
