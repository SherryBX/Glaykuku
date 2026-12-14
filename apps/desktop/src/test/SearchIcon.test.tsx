import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { SearchIcon } from '../bar/SearchIcon';

describe('SearchIcon', () => {
  it('renders 19px thin magnifying glass by default and swaps to loading ring when busy', () => {
    const { rerender } = render(<SearchIcon />);
    const icon = screen.getByTestId('gk-search-icon');
    expect(icon).toHaveAttribute('stroke-width', '1.85');
    expect(screen.queryByTestId('gk-search-loading')).not.toBeInTheDocument();

    rerender(<SearchIcon loading />);
    expect(screen.getByTestId('gk-search-loading')).toBeInTheDocument();
    expect(screen.queryByTestId('gk-search-icon')).not.toBeInTheDocument();
  });
});
