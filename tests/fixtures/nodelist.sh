#!/bin/bash
#SBATCH -w hp-pc,dell-pc
#KSUB --image=python:3.13

python3 -c 'print(1)'
