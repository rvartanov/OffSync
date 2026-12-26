// Before every other script: nothing can change what all objects share. The app does not switch this
// on for its windows, because then it also holds for the sign-in pages, and that of Apple breaks.
Object.freeze(Object.prototype);
