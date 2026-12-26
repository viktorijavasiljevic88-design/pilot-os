const semver=require('semver');const express=require('express');
if(!semver.gt('2.0.0','1.9.9'))process.exit(1);
if(typeof express!=='function')process.exit(2);
console.log('2 checks passed');
