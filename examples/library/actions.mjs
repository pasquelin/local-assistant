// The fictional library, for an application in JavaScript: a program or a page.
export const library = (data, whole) => {
  // Four actions are enough for an example. The Rust example of the repository executes all of them.
  const find = (list, id) => {
    const found = data[list].find(record => record.id === id)
    if (!found) throw new Error(`${id} does not exist`)
    return found
  }
  const has = (text, query = '') => text.toLowerCase().includes(query.toLowerCase())
  const actions = {
    list_books: ({ query }) => data.books.filter(book => has(`${book.title} ${book.author}`, query)),
    list_members: ({ query }) => data.members.filter(member => has(member.name, query)),
    list_loans: ({ memberId, bookId, late }) =>
      data.loans
        .filter(loan => !memberId || loan.memberId === memberId)
        .filter(loan => !bookId || loan.bookId === bookId)
        .filter(loan => !late || loan.daysLeft < 0)
        .map(loan => ({
          ...loan,
          book: find('books', loan.bookId).title,
          member: find('members', loan.memberId).name,
        })),
    extend_loan: ({ loanId, days }) => {
      const loan = find('loans', loanId)
      loan.daysLeft += days
      return loan
    },
  }
  return { application: { ...whole, actions: whole.actions.filter(({ id }) => id in actions) }, actions }
}
